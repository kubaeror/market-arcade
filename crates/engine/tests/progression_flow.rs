#![allow(clippy::too_many_lines)]

//! Task 8 progression integration tests: contacts/trust/perks, quest engine,
//! campaign chapter flow, choices, reset boundaries, Armory Pass lifecycle.

mod common;

const DAY: i64 = 86_400_000;
const TICK: i64 = 300_000;
/// Aligned to a week/rotation boundary (1000 weeks = 250 rotations).
const T0: i64 = 7 * DAY * 1000;

use domain::content::{ObjectiveDef, ObjectiveFilters};
use domain::enums::{ContactId, Difficulty, LockKind, LockScope, ObjectiveKind, Wallet};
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
use engine::world::{World, initialize_new_world, initialize_new_world_with_pricebook};

fn new_world_at(now_ms: i64) -> World {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, 730, now_ms).expect("world")
}

fn new_world() -> World {
    new_world_at(T0)
}

fn full_pricebook_world_at(now_ms: i64) -> World {
    let data_dir = common::repository_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let pricebook_text =
        std::fs::read_to_string(data_dir.join("pricebook.json")).expect("read pricebook.json");
    let book = domain::pricebook::parse_pricebook(&pricebook_text).expect("pricebook parses");
    let sha = "b".repeat(64);
    initialize_new_world_with_pricebook(
        &catalog,
        &content,
        &content.config,
        730,
        now_ms,
        Some((&book, &sha)),
    )
    .expect("full pricebook world")
    .0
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
        assert_eq!(instance.lock_scope, LockScope::Market);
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
fn repeatable_legacy_quests_require_event_progress_and_live_ones_are_one_time() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let live_legacy = ["legacy_3", "legacy_6", "legacy_8", "legacy_9", "legacy_10"];

    // Audit every repeatable quest: only event-accumulated objectives allowed.
    let repeatable_ids: Vec<String> = world
        .progression
        .content
        .quests
        .values()
        .filter(|quest| quest.repeatable)
        .map(|quest| quest.id.clone())
        .collect();
    assert!(!repeatable_ids.is_empty());
    for quest_id in &repeatable_ids {
        let quest = world
            .progression
            .content
            .quests
            .get(quest_id)
            .expect("repeatable quest");
        assert_eq!(quest.category, "legacy");
        for objective in quest
            .objectives
            .iter()
            .chain(quest.optional_objectives.iter())
        {
            let kind = ObjectiveKind::parse(&objective.kind).expect("objective kind");
            assert!(
                !kind.is_live_state(),
                "repeatable quest {quest_id} has live-state objective {}",
                objective.kind
            );
        }
    }
    for quest_id in live_legacy {
        let quest = world
            .progression
            .content
            .quests
            .get(quest_id)
            .expect("legacy quest");
        assert!(
            !quest.repeatable,
            "live-state legacy quest {quest_id} must be one-time"
        );
    }

    world
        .ensure_progression_mut(&alice)
        .expect("progression")
        .legacy_unlocked = true;

    // Real live-objective completion: legacy_3 (own three Covert skins).
    world
        .accept_quest(&alice, "legacy_3", T0)
        .expect("accept legacy_3");
    let ancient_sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| meta.rarity == "rarity_ancient_weapon" && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("ancient weapon sku");
    let ancient_meta = world
        .catalog
        .sku(&ancient_sku)
        .cloned()
        .expect("ancient meta");
    for index in 0..3_i64 {
        world
            .mint_instance(
                &alice,
                &ancient_sku,
                100_000 + index * 1_000,
                ancient_meta.wear.clone(),
                ancient_meta.edition.clone(),
                100,
                "test",
                None,
                None,
            )
            .expect("mint ancient");
    }
    let live_view = world.quest_view(&alice, "legacy_3").expect("legacy_3 view");
    assert!(
        live_view
            .objectives
            .iter()
            .all(|objective| objective.completed)
    );
    let claim = world
        .claim_quest(&alice, "legacy_3", T0)
        .expect("claim legacy_3 completes via live refresh");
    assert_eq!(claim.quest.status, "claimed");
    let balance_after = {
        let balances = world.profile(&alice).expect("profile").balances;
        balances.market_cents + balances.vault_cents
    };
    let xp_after = world.player_progression(&alice).map_or(0, |state| state.xp);
    assert!(
        world.accept_quest(&alice, "legacy_3", T0).is_err(),
        "claimed one-time legacy_3 must reject re-accept"
    );
    assert!(
        world.claim_quest(&alice, "legacy_3", T0).is_err(),
        "claimed one-time legacy_3 must reject second claim"
    );
    let balances_after_retry = {
        let balances = world.profile(&alice).expect("profile").balances;
        balances.market_cents + balances.vault_cents
    };
    assert_eq!(balances_after_retry, balance_after);
    assert_eq!(
        world.player_progression(&alice).map_or(0, |state| state.xp),
        xp_after
    );

    // Every other live-state legacy quest shares the one-time lock.
    for quest_id in ["legacy_6", "legacy_8", "legacy_9", "legacy_10"] {
        world
            .accept_quest(&alice, quest_id, T0)
            .expect("accept live legacy");
        {
            let state = world.ensure_progression_mut(&alice).expect("progression");
            state.quests.get_mut(quest_id).expect("record").status = QuestStatus::Completed;
        }
        let before_balance = {
            let balances = world.profile(&alice).expect("profile").balances;
            balances.market_cents + balances.vault_cents
        };
        let before_xp = world.player_progression(&alice).map_or(0, |state| state.xp);
        world
            .claim_quest(&alice, quest_id, T0)
            .expect("first claim");
        let after_balance = {
            let balances = world.profile(&alice).expect("profile").balances;
            balances.market_cents + balances.vault_cents
        };
        let after_xp = world.player_progression(&alice).map_or(0, |state| state.xp);
        assert!(after_balance > before_balance || after_xp > before_xp);
        assert!(world.accept_quest(&alice, quest_id, T0).is_err());
        assert!(world.claim_quest(&alice, quest_id, T0).is_err());
        let retry_balance = {
            let balances = world.profile(&alice).expect("profile").balances;
            balances.market_cents + balances.vault_cents
        };
        assert_eq!(retry_balance, after_balance);
        assert_eq!(
            world.player_progression(&alice).map_or(0, |state| state.xp),
            after_xp
        );
    }

    // Event-accumulated repeatable legacy_1 still re-arms with fresh progress.
    world
        .accept_quest(&alice, "legacy_1", T0)
        .expect("accept legacy_1");
    let mut profit = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
    profit.realized_cents = 50_000;
    profit.value_cents = 50_000;
    profit.source = Some("market".to_string());
    world.record_progress_event(&alice, profit.clone());
    assert_eq!(
        world
            .quest_view(&alice, "legacy_1")
            .expect("legacy_1 view")
            .status,
        "completed"
    );
    world
        .claim_quest(&alice, "legacy_1", T0)
        .expect("claim legacy_1");
    let second = world
        .accept_quest(&alice, "legacy_1", T0)
        .expect("repeatable legacy_1 re-accept");
    assert_eq!(second.status, "active");
    assert_eq!(
        world
            .quest_view(&alice, "legacy_1")
            .expect("legacy_1 reset view")
            .status,
        "active",
        "re-accepted repeatable quest must require new profit progress"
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
        loot_name: None,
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
    assert!(first.cost_basis_cents <= domain::content::GENERIC_LOOT_MAX_WORST_CASE_TOTAL_FVM_CENTS);
    assert!(
        (domain::content::GENERIC_LOOT_MIN_UNIT_FVM_CENTS
            ..=domain::content::GENERIC_LOOT_MAX_UNIT_FVM_CENTS)
            .contains(&world.sku_fvm_cents(&first.sku))
    );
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
        sku: Some("crate-4669_stack".to_string()),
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
    assert_eq!(grant.sku, "crate-4669_stack");
    assert_eq!(grant.qty, 1);
    let stack = world
        .owned_stacks(&alice)
        .into_iter()
        .find(|stack| stack.id == grant.stack_id.clone().unwrap_or_default())
        .expect("stack");
    assert_eq!(stack.unlock_at_ms, Some(T0 + 21_600_000));
    assert_eq!(stack.lock_kind, Some(LockKind::Reward));
    assert_eq!(stack.lock_scope, LockScope::Market);

    // Generic unique loot includes the maximum float/pattern premium in its
    // unit bound and still stays inside the bounded cost-basis caps.
    let unique_spec = domain::content::LootSpec {
        base_id: Some("skin-f09be63883f9".to_string()),
        quantity: 1,
        ..Default::default()
    };
    let unique_grant = rewards::mint_loot(
        &mut world,
        &alice,
        &unique_spec,
        "unique_loot",
        9,
        "quest_reward",
        T0,
    )
    .expect("unique generic loot");
    let base_fvm = world.sku_fvm_cents(&unique_grant.sku);
    let max_premium_bps = i64::try_from(
        world
            .rules
            .crafting
            .unique_pricing
            .max_attribute_premium_bps(),
    )
    .expect("premium bps");
    let bound_cents = engine::vault::unique::apply_premium(base_fvm, max_premium_bps);
    assert!(unique_grant.cost_basis_cents >= base_fvm);
    assert!(
        unique_grant.cost_basis_cents <= bound_cents,
        "unique loot basis {} exceeds premium-aware bound {bound_cents}",
        unique_grant.cost_basis_cents
    );
    assert!(unique_grant.cost_basis_cents <= domain::content::GENERIC_LOOT_MAX_UNIT_FVM_CENTS);
    let over_cap_unique = domain::content::LootSpec {
        base_id: Some("skin-e30d23329629".to_string()),
        quantity: 1,
        ..Default::default()
    };
    assert!(
        rewards::mint_loot(
            &mut world,
            &alice,
            &over_cap_unique,
            "unique_loot",
            10,
            "quest_reward",
            T0,
        )
        .is_err(),
        "unique base whose premium-adjusted bound exceeds 500c must be rejected"
    );
    let _ = (Wallet::Market, T0);
}

#[test]
fn generic_quest_loot_respects_bounded_value_band_ev_and_determinism() {
    let mut world = full_pricebook_world_at(T0);
    let alice = profile(&mut world, "Alice");
    let spec = domain::content::LootSpec {
        category: Some("stickers".to_string()),
        rarity: Some("rarity_rare".to_string()),
        base_id: None,
        sku: None,
        loot_name: None,
        quantity: 2,
        note: None,
    };
    let mut band_values: Vec<i64> = Vec::new();
    let mut high_outliers = 0usize;
    for (sku, meta) in &world.catalog.skus {
        if meta.category != "stickers"
            || meta.rarity != "rarity_rare"
            || !world.is_sku_tradable(sku)
        {
            continue;
        }
        let fvm = world.sku_fvm_cents(sku);
        if fvm > domain::content::GENERIC_LOOT_MAX_UNIT_FVM_CENTS {
            high_outliers += 1;
        }
        if (domain::content::GENERIC_LOOT_MIN_UNIT_FVM_CENTS
            ..=domain::content::GENERIC_LOOT_MAX_UNIT_FVM_CENTS)
            .contains(&fvm)
        {
            band_values.push(fvm);
        }
    }
    assert!(
        high_outliers > 0,
        "full rare sticker pool must contain high-value outliers excluded by the band"
    );
    assert!(!band_values.is_empty());
    let sum: i128 = band_values.iter().map(|value| i128::from(*value)).sum();
    let count = i128::try_from(band_values.len()).expect("count");
    assert!(
        sum.saturating_mul(2)
            <= i128::from(domain::content::GENERIC_LOOT_MAX_EXPECTED_TOTAL_FVM_CENTS)
                .saturating_mul(count),
        "bounded pool expected total must stay under the configured EV cap"
    );

    let first = rewards::mint_loot(
        &mut world,
        &alice,
        &spec,
        "loot_bounds",
        42,
        "quest_reward",
        T0,
    )
    .expect("first loot");
    let second = rewards::mint_loot(
        &mut world,
        &alice,
        &spec,
        "loot_bounds",
        42,
        "quest_reward",
        T0,
    )
    .expect("repeat loot");
    assert_eq!(first.sku, second.sku, "same salt must resolve identically");

    let mut seen = std::collections::BTreeSet::new();
    for salt in 1..=64_u64 {
        let grant = rewards::mint_loot(
            &mut world,
            &alice,
            &spec,
            "loot_bounds",
            salt,
            "quest_reward",
            T0,
        )
        .expect("loot");
        assert_eq!(grant.qty, 2);
        let unit_fvm = world.sku_fvm_cents(&grant.sku);
        assert!(
            (domain::content::GENERIC_LOOT_MIN_UNIT_FVM_CENTS
                ..=domain::content::GENERIC_LOOT_MAX_UNIT_FVM_CENTS)
                .contains(&unit_fvm),
            "loot SKU {} unit FVM {unit_fvm} outside bounded band",
            grant.sku
        );
        assert_eq!(grant.cost_basis_cents, unit_fvm * 2);
        assert!(
            grant.cost_basis_cents <= domain::content::GENERIC_LOOT_MAX_WORST_CASE_TOTAL_FVM_CENTS
        );
        seen.insert(grant.sku);
    }
    assert!(
        seen.len() > 8,
        "deterministic sampling should span multiple bounded SKUs"
    );
}

#[test]
fn generic_loot_mint_rejects_quantity_total_above_worst_case_cap() {
    let mut world = new_world();
    let alice = profile(&mut world, "QuantityLoot");
    // Pick a stackable base whose every tradable SKU is individually inside
    // the generic band (>333c and <=500c) so quantity 3 exceeds the 1,000c
    // worst-case total even after deterministic resolution.
    let base_id = world
        .catalog
        .skus
        .iter()
        .find_map(|(sku, meta)| {
            if !meta.stackable || !world.is_sku_tradable(sku) {
                return None;
            }
            let base = meta.base_id.clone();
            let mut candidates = 0usize;
            for (other_sku, other_meta) in &world.catalog.skus {
                if other_meta.base_id != base || !world.is_sku_tradable(other_sku) {
                    continue;
                }
                let fvm = world.sku_fvm_cents(other_sku);
                if !other_meta.stackable || !(334..=500).contains(&fvm) {
                    return None;
                }
                candidates += 1;
            }
            (candidates > 0).then_some(base)
        })
        .expect("curated catalog has a stackable base in the 334..=500c band");
    let spec = domain::content::LootSpec {
        base_id: Some(base_id.clone()),
        quantity: 3,
        ..Default::default()
    };
    match rewards::mint_loot(
        &mut world,
        &alice,
        &spec,
        "generic_total_cap",
        1,
        "quest_reward",
        T0,
    ) {
        Err(WorldError::QuestNotAvailable(message)) => {
            assert!(
                message.contains("generic loot value bound exceeded"),
                "unexpected rejection message: {message}"
            );
        }
        other => panic!("quantity-driven generic loot above total cap must fail: {other:?}"),
    }
    // Same base at quantity 2 (<= 1,000c with >333c units? 2*500 = 1000);
    // choose a unit <=500 so quantity 2 passes the total cap and mints.
    let ok_spec = domain::content::LootSpec {
        base_id: Some(base_id),
        quantity: 2,
        ..Default::default()
    };
    let grant = rewards::mint_loot(
        &mut world,
        &alice,
        &ok_spec,
        "generic_total_cap",
        1,
        "quest_reward",
        T0,
    )
    .expect("quantity 2 within worst-case cap");
    assert!(grant.cost_basis_cents <= domain::content::GENERIC_LOOT_MAX_WORST_CASE_TOTAL_FVM_CENTS);
}

fn real_market_trade(world: &mut World, buyer: &str, now: i64) -> String {
    let sku = "sticker-34_stack".to_string();
    let actor = format!("bot_tester_{}", world.market.next_trade_serial);
    world
        .mint_stack(&actor, &sku, 2, 100, "test", None, None)
        .expect("mint");
    let sell = engine::market::requests::OrderRequest {
        kind: "limit".into(),
        side: "sell".into(),
        sku: sku.clone(),
        price_cents: Some(200),
        qty: 1,
        ..Default::default()
    };
    world.place_order(&actor, &sell, now).expect("sell rests");
    let buy = engine::market::requests::OrderRequest {
        kind: "market".into(),
        side: "buy".into(),
        sku: sku.clone(),
        qty: 1,
        max_price_per_unit_cents: Some(200),
        ..Default::default()
    };
    let fill = world.place_order(buyer, &buy, now).expect("buy fill");
    assert_eq!(fill.trades.len(), 1);
    sku
}

#[test]
fn active_world_event_kinds_drive_trade_filters_and_witness_filters() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    // Advance campaign state to chapter 6 so camp_6_2 is active.
    let campaign_to_five: Vec<String> = world
        .progression
        .content
        .quests
        .values()
        .filter(|quest| {
            quest.category == "campaign" && quest.chapter.is_some_and(|chapter| chapter <= 5)
        })
        .map(|quest| quest.id.clone())
        .collect();
    {
        let state = world.ensure_progression_mut(&alice).expect("state");
        for id in campaign_to_five {
            let mut record =
                engine::progression::state::QuestRecord::new(QuestStatus::Claimed, None);
            record.completed_at_ms = Some(T0);
            record.claimed_at_ms = Some(T0);
            record.objectives = vec![engine::progression::state::ObjectiveProgress {
                count: 99,
                value_cents: 99_999,
            }];
            state.quests.insert(id, record);
        }
    }
    engine::progression::quests::ensure_auto_quests(&mut world, &alice, T0);
    assert_eq!(
        world.quest_view(&alice, "camp_6_2").map(|q| q.status),
        Some("active".to_string())
    );
    // Real trades without any active world event do not match event_kinds.
    real_market_trade(&mut world, &alice, T0);
    real_market_trade(&mut world, &alice, T0);
    let view = world.quest_view(&alice, "camp_6_2").expect("view");
    assert_eq!(view.status, "active");
    assert_eq!(
        view.objectives[0].current_count, 0,
        "trades outside active world event must not count"
    );
    // Activate a world event through the Task 9 engine hook; real trades now count.
    world.set_active_event_kinds(&["major".to_string()]);
    assert_eq!(world.active_event_kinds(), vec!["major".to_string()]);
    real_market_trade(&mut world, &alice, T0);
    real_market_trade(&mut world, &alice, T0);
    let view = world.quest_view(&alice, "camp_6_2").expect("view");
    assert_eq!(view.status, "completed");
    // Deactivate and verify clearing.
    world.deactivate_event_kind("major");
    assert!(world.active_event_kinds().is_empty());

    // Witness objectives still use the witnessed event_kind even with no active
    // world-event snapshot (and reject unrelated witnessed kinds).
    {
        let state = world.ensure_progression_mut(&alice).expect("state");
        let mut record = engine::progression::state::QuestRecord::new(QuestStatus::Active, None);
        record.accepted_at_ms = Some(T0);
        record.objectives = vec![engine::progression::state::ObjectiveProgress::default()];
        state.quests.insert("camp_11_1".to_string(), record);
    }
    world.record_event_witness(&alice, "major");
    assert_eq!(
        world.quest_view(&alice, "camp_11_1").map(|q| q.status),
        Some("active".to_string())
    );
    world.record_event_witness(&alice, "bankruptcy_wave");
    assert_eq!(
        world.quest_view(&alice, "camp_11_1").map(|q| q.status),
        Some("completed".to_string())
    );
}

fn activate_quest_record(world: &mut World, profile_id: &str, quest_id: &str) {
    let quest = world
        .progression
        .content
        .quests
        .get(quest_id)
        .cloned()
        .expect("quest");
    let now_world = world.world_time_ms;
    let state = world.ensure_progression_mut(profile_id).expect("state");
    let mut record = engine::progression::state::QuestRecord::new(QuestStatus::Active, None);
    record.accepted_at_ms = Some(now_world);
    record.objectives =
        vec![engine::progression::state::ObjectiveProgress::default(); quest.objectives.len()];
    record.optional_objectives = vec![
        engine::progression::state::ObjectiveProgress::default();
        quest.optional_objectives.len()
    ];
    state.quests.insert(quest_id.to_string(), record);
}

fn boost_until_profit(
    world: &mut World,
    profile_id: &str,
    request: &engine::vault::BuybackRequest,
    cost_basis_cents: i64,
    target_profit_cents: i64,
    max_steps: usize,
) {
    for _ in 0..max_steps {
        if let Ok(preview) = world.preview_buyback(profile_id, request)
            && preview.total_cents.saturating_sub(cost_basis_cents) >= target_profit_cents
        {
            return;
        }
        let sku = request
            .items
            .first()
            .and_then(|item| {
                item.sku.clone().or_else(|| {
                    item.instance_id
                        .as_deref()
                        .and_then(|id| world.inventory.instances.get(id))
                        .map(|instance| instance.sku.clone())
                })
            })
            .expect("line sku");
        let _ = world.apply_reference_shock(&sku, 3_000);
        world.advance_ticks(1);
    }
}

#[test]
fn armory_and_liquidation_sourced_profit_cover_all_source_filtered_objectives() {
    let mut now = T0 + 28 * DAY;
    let mut world = new_world_at(now);
    let alice = world
        .create_profile("Alice", Difficulty::Casual, None, now)
        .expect("profile")
        .id;
    // `legacy_4` now requires $50 realized Armory-sourced profit, achievable
    // within the capped per-profile Armory value budget
    // (FVM * profile_limit <= $100).
    let armory_quests = ["camp_9_4", "path_signal_15_2", "hana_sato_m4", "legacy_4"];
    let liquidation_quests = [
        "camp_11_3",
        "path_architect_14_2",
        "elias_ward_m2",
        "elias_ward_m5",
        "legacy_5",
    ];
    for quest_id in armory_quests.iter().chain(liquidation_quests.iter()) {
        activate_quest_record(&mut world, &alice, quest_id);
    }
    // Path chapter campaign quests are frozen unless their path is active.
    world
        .ensure_progression_mut(&alice)
        .expect("state")
        .active_path = Some("signal".to_string());

    // Real Armory flow: buy passes, earn XP, redeem a stackable rotation offer
    // up to its profile limit, wait out reward locks, boost prices and sell the
    // whole stack in one armory-sourced sale. The capped armory sale completes
    // legacy_4 through normal capped mechanics.
    for _ in 0..3 {
        armory::buy_armory_pass(&mut world, &alice, now).expect("pass");
    }
    armory::earn_profile_xp(&mut world, &alice, "quest", 5_000, now);
    armory::grant_armory_credits(&mut world, &alice, 5_000, "test", now);
    let rotation = armory::current_rotation_index(&world);
    let offer = armory::armory_offers(&world, rotation)
        .into_iter()
        .filter(|offer| offer.stackable)
        .max_by_key(|offer| {
            world.sku_fvm_cents(&offer.sku) * i64::try_from(offer.profile_limit).unwrap_or(1)
        })
        .expect("stackable offer");
    let copies = offer.profile_limit.max(1);
    let first_redemption =
        armory::redeem_armory_offer(&mut world, &alice, &offer.id, now).expect("redeem first copy");
    for _ in 1..copies {
        armory::redeem_armory_offer(&mut world, &alice, &offer.id, now).expect("redeem copy");
    }
    let stack_id = first_redemption
        .redemption
        .stack_id
        .clone()
        .expect("stackable armory reward");
    // Wait out the 6h armory reward locks (72 ticks) before selling.
    world.advance_ticks(80);
    now = world.world_time_ms;
    let stack = world
        .inventory
        .stacks
        .get(&stack_id)
        .cloned()
        .expect("armory stack");
    assert_eq!(
        stack.qty, copies,
        "repeated redemptions merge into one stack"
    );
    assert_eq!(stack.effective_origin_source(), "armory");
    let cost_basis = stack.cost_basis_total_cents;
    let request = engine::vault::BuybackRequest {
        items: vec![engine::vault::BuybackLineRequest {
            instance_id: None,
            sku: Some(stack.sku.clone()),
            qty: Some(stack.qty),
            stack_id: None,
        }],
    };
    boost_until_profit(&mut world, &alice, &request, cost_basis, 5_000, 25);
    let sale = world
        .execute_buyback(&alice, &request, now)
        .expect("armory buyback");
    let armory_profit = sale.total_cents.saturating_sub(cost_basis);
    assert!(
        armory_profit >= 5_000,
        "armory stack sale profit {armory_profit}"
    );
    assert!(
        armory_profit < 20_000,
        "capped armory stack sale must stay bounded under the per-profile cap"
    );
    for quest_id in armory_quests {
        let view = world.quest_view(&alice, quest_id).expect("view");
        assert_eq!(
            view.status, "completed",
            "armory source filter should complete {quest_id}"
        );
    }
    for quest_id in liquidation_quests {
        let view = world.quest_view(&alice, quest_id).expect("view");
        assert_ne!(
            view.status, "completed",
            "armory sale must not satisfy liquidation filter {quest_id}"
        );
    }

    // Real liquidation flow: unlock Elias L2, create liquidation lots, buy one,
    // wait out purchase lock, boost and sell the liquidation-sourced item.
    world
        .ensure_progression_mut(&alice)
        .expect("state")
        .active_path = Some("architect".to_string());
    contacts_api::unlock_contact(&mut world, &alice, ContactId::EliasWard, "test", now);
    contacts_api::grant_trust_xp(&mut world, &alice, ContactId::EliasWard, 1_000, "test", now);
    assert_eq!(world.contact_level(&alice, ContactId::EliasWard).0, 2);
    let firm = "bot_failed_firm";
    let unique = "skin-6dbefc59c1b9_fn_stattrak";
    let instance_id = world
        .mint_instance(
            firm,
            unique,
            100_000,
            Some("fn".into()),
            Some("stattrak".into()),
            10_000,
            "firm",
            None,
            None,
        )
        .expect("mint firm item");
    let lot = world
        .create_liquidation_lot(
            firm,
            &engine::lots::CreateLiquidationRequest {
                title: "Failed firm liquidation".to_string(),
                description: "Forced sale".to_string(),
                instances: vec![instance_id.clone()],
                start_price_cents: 50,
                buy_now_cents: Some(100),
                duration_ms: 21_600_000,
                source: "liquidation:firm".to_string(),
                ..Default::default()
            },
            now,
        )
        .expect("liquidation lot");
    world
        .buy_lot_now(&alice, &lot.id, now)
        .expect("buy liquidation lot");
    let bought = world
        .inventory
        .instances
        .get(&instance_id)
        .cloned()
        .expect("bought");
    assert_eq!(bought.owner_id, alice);
    assert_eq!(bought.effective_origin_source(), "liquidation");
    world.advance_ticks(10);
    let request = engine::vault::BuybackRequest {
        items: vec![engine::vault::BuybackLineRequest {
            instance_id: Some(instance_id.clone()),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    boost_until_profit(
        &mut world,
        &alice,
        &request,
        bought.cost_basis_cents,
        25_000,
        25,
    );
    let sale = world
        .execute_buyback(&alice, &request, now)
        .expect("liquidation buyback");
    assert!(sale.total_cents - bought.cost_basis_cents >= 25_000);
    for quest_id in liquidation_quests {
        let view = world.quest_view(&alice, quest_id).expect("view");
        assert_eq!(
            view.status, "completed",
            "liquidation source filter should complete {quest_id}"
        );
    }
}

#[test]
fn otc_trade_records_trade_objective_xp_and_trust() {
    let mut world = new_world();
    let alice = world
        .create_profile("Alice", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    world
        .ensure_progression_mut(&alice)
        .expect("state")
        .active_path = Some("architect".to_string());
    activate_quest_record(&mut world, &alice, "path_architect_14_1");
    activate_quest_record(&mut world, &alice, "path_architect_16_2");
    contacts_api::grant_trust_xp(&mut world, &alice, ContactId::MaraVoss, 3_000, "test", T0);
    assert_eq!(world.contact_level(&alice, ContactId::MaraVoss).0, 3);
    engine::progression::quests::ensure_auto_quests(&mut world, &alice, T0);
    assert_eq!(
        world.quest_view(&alice, "mara_voss_m3").map(|q| q.status),
        Some("active".to_string())
    );
    let desk_sku = world
        .inventory
        .stacks
        .values()
        .filter(|stack| {
            stack.owner_id == "contact_mara_voss" && stack.qty >= 50 && stack.sku.contains("_stack")
        })
        .map(|stack| stack.sku.clone())
        .min()
        .expect("desk stack");
    let mut chosen = None;
    for qty in 1..=400u64 {
        let Ok(quote) = world.quote_otc(
            &alice,
            &engine::exchange::OtcQuoteRequest {
                desk: "liquidity".to_string(),
                side: "buy".to_string(),
                sku: desk_sku.clone(),
                qty,
                unit_price_cents: None,
            },
        ) else {
            continue;
        };
        if quote.executable {
            chosen = Some((qty, quote));
            break;
        }
    }
    let (qty, quote) = chosen.expect("executable OTC buy");
    // Activate an armory pass to observe armory XP accrual and record trust/xp.
    armory::buy_armory_pass(&mut world, &alice, T0).expect("pass");
    let xp_before = world.player_progression(&alice).map_or(0, |state| state.xp);
    let trust_before = world
        .profile(&alice)
        .and_then(|profile| profile.contacts.get(&ContactId::MaraVoss))
        .map_or(0, |state| state.xp);
    let pass_xp_before = world
        .armory_state_for(&alice)
        .map_or(0, |state| state.passes[0].xp_credit_progress);
    world
        .execute_otc(
            &alice,
            &engine::exchange::OtcQuoteRequest {
                desk: "liquidity".to_string(),
                side: "buy".to_string(),
                sku: desk_sku.clone(),
                qty,
                unit_price_cents: Some(quote.quote_price_cents),
            },
            T0,
        )
        .expect("otc buy");
    let view = world.quest_view(&alice, "mara_voss_m3").expect("view");
    assert_eq!(view.status, "completed", "OTC trade_count venue filter");
    assert_eq!(
        world.player_progression(&alice).map_or(0, |state| state.xp),
        xp_before + armory::XP_VAULT_TRADE
    );
    assert_eq!(
        world
            .profile(&alice)
            .and_then(|profile| profile.contacts.get(&ContactId::MaraVoss))
            .map_or(0, |state| state.xp),
        trust_before + contacts_api::TRUST_XP_OTC_TRADE
    );
    assert_eq!(
        world
            .armory_state_for(&alice)
            .map_or(0, |state| state.passes[0].xp_credit_progress),
        pass_xp_before + u32::try_from(armory::XP_VAULT_TRADE).unwrap_or(0)
    );
    // Architect path objectives: liquidation lot purchase + real OTC trade
    // (14_1), and realized profit >= $100 + OTC trade (16_2).
    contacts_api::unlock_contact(&mut world, &alice, ContactId::EliasWard, "test", T0);
    contacts_api::grant_trust_xp(&mut world, &alice, ContactId::EliasWard, 1_000, "test", T0);
    let liq_sku = high_value_sku(&world, 11);
    let liq_id = buy_liquidation_lot(&mut world, "bot_failed_firm", &alice, &liq_sku, T0);
    world.advance_ticks(10);
    let now = world.world_time_ms;
    let liq_basis = world
        .inventory
        .instances
        .get(&liq_id)
        .expect("liquidation item")
        .cost_basis_cents;
    let request = engine::vault::BuybackRequest {
        items: vec![engine::vault::BuybackLineRequest {
            instance_id: Some(liq_id),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    boost_until_profit(&mut world, &alice, &request, liq_basis, 12_000, 60);
    let preview = world
        .preview_buyback(&alice, &request)
        .expect("liquidation profit preview");
    assert!(preview.total_cents - liq_basis >= 12_000);
    world
        .execute_buyback(&alice, &request, now)
        .expect("liquidation profit sale");
    for quest_id in ["path_architect_14_1", "path_architect_16_2"] {
        let view = world.quest_view(&alice, quest_id).expect("path view");
        assert!(
            view.objectives.iter().all(|objective| objective.completed),
            "{quest_id} objectives should be complete: {:?}",
            view.objectives
                .iter()
                .map(|o| (&o.kind, o.current_count, o.target_count, o.completed))
                .collect::<Vec<_>>()
        );
        if view.status == "choice_required" {
            let choice_id = world
                .progression
                .content
                .quests
                .get(quest_id)
                .expect("quest")
                .choices
                .first()
                .expect("choice")
                .id
                .clone();
            world
                .choose_quest(&alice, quest_id, &choice_id, now)
                .expect("choose path quest");
        }
        assert_eq!(
            world.quest_view(&alice, quest_id).map(|q| q.status),
            Some("completed".to_string()),
            "{quest_id} should complete"
        );
    }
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

#[test]
fn armory_bot_actor_participation_quotas_and_profile_compat() {
    let mut world = new_world();
    let bot = "bot_flipper_armory";
    engine::economy::ensure_funded_venue_seed_account(&mut world, bot, T0)
        .expect("explicit bot funding");
    let vault_before = world.venue_balance(bot, Wallet::Vault);
    let treasury_before = world.vault.house.treasury.reserve_cents;
    // XP before activation is not banked for bot actors either.
    armory::earn_profile_xp(&mut world, bot, "quest", 500, T0);
    assert_eq!(world.armory_credits_for(bot), 0);
    assert!(world.armory_state_for(bot).is_none());
    let pass = armory::buy_armory_pass(&mut world, bot, T0).expect("bot pass");
    assert_eq!(pass.xp_credit_progress, 0);
    assert_eq!(
        world.venue_balance(bot, Wallet::Vault),
        vault_before - world.rules.armory.pass_price_cents
    );
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        treasury_before + world.rules.armory.pass_price_cents
    );
    assert!(world.profile(bot).is_none());
    armory::earn_profile_xp(&mut world, bot, "quest", 5_000, T0);
    {
        let state = world.armory_state_for(bot).expect("actor state");
        assert_eq!(state.credits, 40);
        assert_eq!(state.active_pass_count(), 0);
        assert!(state.passes[0].completed);
    }
    // Same max 5 active passes rule for bots.
    for _ in 0..5 {
        armory::buy_armory_pass(&mut world, bot, T0).expect("bot slot");
    }
    assert!(matches!(
        armory::buy_armory_pass(&mut world, bot, T0),
        Err(WorldError::ArmoryPassLimit { max: 5 })
    ));
    // Configurable bot redemption quotas (per offer and per rotation).
    let bot2 = "bot_sniper_armory";
    engine::economy::ensure_funded_venue_seed_account(&mut world, bot2, T0)
        .expect("explicit bot funding");
    armory::grant_armory_credits(&mut world, bot2, 10_000, "test", T0);
    world.rules.armory.bot_redemption_limit_per_offer = 2;
    world.rules.armory.bot_redemption_limit_per_rotation = 3;
    let rotation = armory::current_rotation_index(&world);
    let offers = armory::armory_offers(&world, rotation);
    let first_offer = offers[0].clone();
    let second_offer = offers[1].clone();
    let first =
        armory::redeem_armory_offer(&mut world, bot2, &first_offer.id, T0).expect("redeem1");
    assert_eq!(
        world
            .inventory
            .instances
            .get(first.redemption.instance_id.as_deref().unwrap_or(""))
            .map(|instance| instance.owner_id.clone())
            .or_else(|| {
                world
                    .inventory
                    .stacks
                    .get(first.redemption.stack_id.as_deref().unwrap_or(""))
                    .map(|stack| stack.owner_id.clone())
            }),
        Some(bot2.to_string())
    );
    let views = world.armory_offer_views(bot2);
    let first_view = views
        .iter()
        .find(|view| view.offer.id == first_offer.id)
        .expect("first view");
    assert_eq!(first_view.redeemed, 1);
    assert_eq!(first_view.remaining_limit, 1, "bot per-offer quota is 2");
    assert!(first_view.can_redeem);
    armory::redeem_armory_offer(&mut world, bot2, &first_view.offer.id, T0).expect("redeem2");
    let views = world.armory_offer_views(bot2);
    let first_view = views
        .iter()
        .find(|view| view.offer.id == first_offer.id)
        .expect("first view after 2");
    assert_eq!(first_view.remaining_limit, 0);
    assert!(!first_view.can_redeem);
    let second_view = views
        .iter()
        .find(|view| view.offer.id == second_offer.id)
        .expect("second view");
    assert_eq!(
        second_view.remaining_limit, 1,
        "bot rotation quota leaves one unit after two redemptions"
    );
    assert!(second_view.can_redeem);
    assert!(matches!(
        armory::redeem_armory_offer(&mut world, bot2, &first_offer.id, T0),
        Err(WorldError::ArmoryRedeemLimit { max: 2, .. })
    ));
    armory::redeem_armory_offer(&mut world, bot2, &second_offer.id, T0).expect("redeem3");
    let views = world.armory_offer_views(bot2);
    let second_view = views
        .iter()
        .find(|view| view.offer.id == second_offer.id)
        .expect("second view after 3");
    assert_eq!(second_view.remaining_limit, 0);
    assert!(!second_view.can_redeem);
    match armory::redeem_armory_offer(&mut world, bot2, &second_offer.id, T0) {
        Err(WorldError::ArmoryRedeemLimit { offer, max }) => {
            assert!(
                offer.starts_with("rotation:"),
                "rotation quota error: {offer}"
            );
            assert_eq!(max, 3);
        }
        other => panic!("expected rotation quota error, got {other:?}"),
    }

    // Profile compatibility: missing progression entry auto-initializes instead
    // of returning profile_not_found.
    let profile_id = profile(&mut world, "Alice");
    world.progression.players.remove(&profile_id);
    assert!(matches!(
        armory::redeem_armory_offer(&mut world, &profile_id, &first_offer.id, T0),
        Err(WorldError::ArmoryInsufficientCredits { .. })
    ));
    armory::buy_armory_pass(&mut world, &profile_id, T0).expect("profile pass");
    assert!(world.player_progression(&profile_id).is_some());
    armory::earn_profile_xp(&mut world, &profile_id, "quest", 5_000, T0);
    assert_eq!(world.armory_credits_for(&profile_id), 40);
    let profile_redeem = armory::redeem_armory_offer(&mut world, &profile_id, &first_offer.id, T0)
        .expect("profile redeem");
    assert_eq!(
        profile_redeem.credits_after,
        40 - i64::try_from(first_offer.cost_credits).unwrap_or(0)
    );
    assert_eq!(world.armory_status_view(&profile_id).offers.len(), 12);
}

fn vault_stack_sku(world: &World, index: usize) -> String {
    let mut skus: Vec<String> = world
        .vault
        .skus
        .keys()
        .filter(|sku| {
            world.vault_stock_units(sku) > 0
                && world
                    .catalog
                    .sku(sku)
                    .is_some_and(|meta| meta.stackable && meta.seed_price_cents <= 5_000)
        })
        .cloned()
        .collect();
    skus.sort();
    skus[index % skus.len()].clone()
}

fn vault_purchase(world: &mut World, alice: &str, sku: &str, qty: u64, now: i64) {
    world
        .execute_checkout(
            alice,
            &engine::vault::CheckoutRequest {
                items: vec![engine::vault::CheckoutLineRequest {
                    instance_id: None,
                    sku: Some(sku.to_string()),
                    qty: Some(qty),
                    expected_unit_price_cents: None,
                }],
                expected_total_cents: None,
                accept_changed: true,
            },
            now,
        )
        .unwrap_or_else(|err| panic!("vault purchase {sku}: {err:?}"));
}

fn vault_promo_purchase(world: &mut World, alice: &str, sku: &str, now: i64) {
    world
        .create_vault_promo(sku, "clearance", 3_000, 1, now, now + 3_600_000)
        .expect("promo");
    vault_purchase(world, alice, sku, 1, now);
}

fn high_value_sku(world: &World, index: usize) -> String {
    let mut skus: Vec<(String, i64)> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 40_000)
        .map(|(id, meta)| (id.clone(), meta.seed_price_cents))
        .collect();
    skus.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    skus[index % skus.len()].0.clone()
}

fn mint_unique_item(world: &mut World, owner: &str, sku: &str, basis: i64) -> String {
    let meta = world.catalog.sku(sku).expect("sku meta").clone();
    world
        .mint_instance(
            owner,
            sku,
            100_000,
            meta.wear.clone(),
            meta.edition.clone(),
            basis,
            "test",
            None,
            None,
        )
        .expect("mint unique")
}

fn buyback_unique_profitable(world: &mut World, alice: &str, sku: &str, min_profit: i64, now: i64) {
    let id = mint_unique_item(world, alice, sku, 100);
    let request = engine::vault::BuybackRequest {
        items: vec![engine::vault::BuybackLineRequest {
            instance_id: Some(id),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    boost_until_profit(world, alice, &request, 100, min_profit, 60);
    let preview = world
        .preview_buyback(alice, &request)
        .unwrap_or_else(|err| panic!("buyback preview {sku}: {err:?}"));
    assert!(
        preview.total_cents - 100 >= min_profit,
        "buyback {sku} profit {} < {min_profit}",
        preview.total_cents - 100
    );
    world
        .execute_buyback(alice, &request, now)
        .unwrap_or_else(|err| panic!("buyback {sku}: {err:?}"));
}

fn exchange_trade_with(world: &mut World, alice: &str, partner_id: &str, now: i64) {
    use engine::exchange::{
        ExchangeOfferRequest, PartnerItemSide, StackLine, partner_inventory,
        partner_line_value_cents, resolve_partner,
    };
    let partner = resolve_partner(world, partner_id, Some(alice)).expect("partner");
    let mut inventory = partner_inventory(world, &partner);
    if inventory.is_empty() {
        world
            .mint_stack(
                &partner.actor_id,
                "sticker-34_stack",
                2,
                100,
                "seed",
                None,
                None,
            )
            .expect("seed partner stack");
        inventory = partner_inventory(world, &partner);
    }
    let sku = inventory
        .into_iter()
        .find(|item| item.kind == "stack" && item.qty > 0)
        .expect("partner stack")
        .sku;
    let unit_value = partner_line_value_cents(
        world,
        partner.model,
        &sku,
        None,
        1,
        PartnerItemSide::PartnerGives,
    );
    let topup =
        engine::valuation::mul_div_sat(unit_value, 10_000 + partner.model.margin_bps(), 10_000);
    let request = ExchangeOfferRequest {
        partner_id: partner_id.to_string(),
        receive_stacks: vec![StackLine { sku, qty: 1 }],
        profile_topup_cents: topup,
        ..ExchangeOfferRequest::default()
    };
    let offer = world
        .create_exchange_offer(alice, &request, now)
        .unwrap_or_else(|err| panic!("exchange offer {partner_id}: {err:?}"));
    assert_eq!(offer.status, engine::exchange::OfferStatus::Accepted);
}

fn post_and_fulfill_wanted(world: &mut World, poster: &str, fulfiller: &str, sku: &str, now: i64) {
    let ad = world
        .create_wanted_ad(
            poster,
            &engine::wanted::WantedAdRequest {
                criteria: engine::wanted::WantedCriteria {
                    sku: Some(sku.to_string()),
                    ..engine::wanted::WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(86_400_000),
                title: "Need item".to_string(),
            },
            now,
        )
        .expect("wanted ad");
    world
        .mint_stack(fulfiller, sku, 1, 50, "test", None, None)
        .expect("mint fulfill");
    world
        .fulfill_wanted_ad(
            fulfiller,
            &ad.id,
            &engine::wanted::WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![engine::wanted::stack_line(sku, 1)],
            },
            now,
        )
        .expect("wanted fulfill");
}

fn post_wanted_ad(world: &mut World, poster: &str, sku: &str, now: i64) {
    world
        .create_wanted_ad(
            poster,
            &engine::wanted::WantedAdRequest {
                criteria: engine::wanted::WantedCriteria {
                    sku: Some(sku.to_string()),
                    ..engine::wanted::WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(86_400_000),
                title: "Wanted item".to_string(),
            },
            now,
        )
        .expect("wanted post");
}

fn apply_stickers_to_new_skin(world: &mut World, alice: &str, qty: u64, now: i64) {
    let skin_id = world
        .mint_instance(
            alice,
            "skin-24736fc09703_fn_normal",
            100_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            300,
            "test",
            None,
            None,
        )
        .expect("skin");
    world
        .mint_stack(alice, "sticker-34_stack", qty, 50, "test", None, None)
        .expect("stickers");
    world
        .apply_sticker_craft(
            alice,
            &skin_id,
            &engine::items::StickerCraftRequest {
                stickers: vec![engine::items::StickerLineRequest {
                    sku: "sticker-34_stack".to_string(),
                    qty,
                }],
            },
            now,
        )
        .expect("apply stickers");
}

fn quiet_bid_trades(world: &mut World, alice: &str, count: usize, now: i64) {
    use engine::quiet::{QuietIndicationRequest, QuietIndicationSide};
    contacts_api::unlock_contact(world, alice, ContactId::CipherNowak, "test", now);
    let indications = world.quiet_indications(alice).expect("indications");
    let bid = indications
        .iter()
        .find(|indication| {
            indication.side == QuietIndicationSide::Bid
                && indication.stackable
                && indication.qty_remaining >= count as u64
        })
        .cloned()
        .expect("bid indication");
    world
        .mint_stack(alice, &bid.sku, count as u64, 100, "test", None, None)
        .expect("mint quiet stack");
    for _ in 0..count {
        let request = QuietIndicationRequest {
            indication_id: bid.id.clone(),
            qty: 1,
            give_instances: Vec::new(),
            give_stacks: vec![engine::venues::StackLine {
                sku: bid.sku.clone(),
                qty: 1,
            }],
        };
        world
            .preview_quiet_indication(alice, &request)
            .expect("quiet preview");
        world
            .execute_quiet_indication(alice, &request, now)
            .expect("quiet trade");
    }
}

fn buy_liquidation_lot(world: &mut World, firm: &str, alice: &str, sku: &str, now: i64) -> String {
    let instance_id = mint_unique_item(world, firm, sku, 100);
    let lot = world
        .create_liquidation_lot(
            firm,
            &engine::lots::CreateLiquidationRequest {
                title: "Failed firm liquidation".to_string(),
                description: "Forced sale".to_string(),
                instances: vec![instance_id.clone()],
                start_price_cents: 50,
                buy_now_cents: Some(100),
                duration_ms: 21_600_000,
                source: "liquidation:firm".to_string(),
                ..Default::default()
            },
            now,
        )
        .expect("liquidation lot");
    world
        .buy_lot_now(alice, &lot.id, now)
        .expect("buy liquidation lot");
    instance_id
}

fn fulfill_and_claim_quest(world: &mut World, alice: &str, quest_id: &str, now: i64) {
    let view = world
        .quest_view(alice, quest_id)
        .unwrap_or_else(|| panic!("missing quest {quest_id}"));
    if view.status == "choice_required" {
        let choice_id = world
            .progression
            .content
            .quests
            .get(quest_id)
            .expect("quest def")
            .choices
            .first()
            .expect("choice")
            .id
            .clone();
        world
            .choose_quest(alice, quest_id, &choice_id, now)
            .expect("choose quest");
    }
    let view = world.quest_view(alice, quest_id).expect("quest view");
    assert_eq!(
        view.status,
        "completed",
        "quest {quest_id} not complete: {:?}",
        view.objectives
            .iter()
            .map(|o| (&o.kind, o.current_count, o.target_count, o.completed))
            .collect::<Vec<_>>()
    );
    let claim = world
        .claim_quest(alice, quest_id, now)
        .unwrap_or_else(|err| panic!("claim {quest_id}: {err:?}"));
    assert_eq!(claim.quest.status, "claimed");
}

fn claim_chapter(world: &mut World, alice: &str, chapter: u8, now: i64) {
    engine::progression::quests::ensure_auto_quests(world, alice, now);
    let mut ids: Vec<String> = world
        .progression
        .content
        .quests
        .values()
        .filter(|quest| quest.category == "campaign" && quest.chapter == Some(chapter))
        .map(|quest| quest.id.clone())
        .collect();
    ids.sort();
    for id in ids {
        fulfill_and_claim_quest(world, alice, &id, now);
    }
    engine::progression::quests::ensure_auto_quests(world, alice, now);
}

#[test]
fn real_engine_campaign_chapters_one_through_eleven() {
    let mut world = new_world();
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("alice")
        .id;
    let bob = world
        .create_profile("Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    let mut now = T0;
    engine::progression::quests::ensure_auto_quests(&mut world, &alice, now);

    // Chapter 1.
    real_market_trade(&mut world, &alice, now);
    let sku0 = vault_stack_sku(&world, 0);
    vault_purchase(&mut world, &alice, &sku0, 1, now);
    let rest = engine::market::requests::OrderRequest {
        kind: "limit".into(),
        side: "buy".into(),
        sku: "sticker-34_stack".into(),
        price_cents: Some(10),
        qty: 1,
        ..Default::default()
    };
    world
        .place_order(&alice, &rest, now)
        .expect("resting order");
    world.record_article_read(&alice, "newsroom_headlines", false);
    world.record_article_read(&alice, "newsroom_headlines", false);
    claim_chapter(&mut world, &alice, 1, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 2);

    // Chapter 2.
    let sku1 = vault_stack_sku(&world, 1);
    vault_promo_purchase(&mut world, &alice, &sku1, now);
    real_market_trade(&mut world, &alice, now);
    real_market_trade(&mut world, &alice, now);
    for index in 1..=3 {
        let sku = high_value_sku(&world, index);
        buyback_unique_profitable(&mut world, &alice, &sku, 600, now);
    }
    claim_chapter(&mut world, &alice, 2, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 3);

    // Chapter 3.
    world
        .mint_stack(&alice, "crate-4090_stack", 1, 100, "test", None, None)
        .expect("capsule");
    world
        .open_containers(
            &alice,
            &engine::items::ContainerOpenRequest {
                sku: "crate-4090_stack".into(),
                qty: Some(1),
                all_possible: None,
            },
            now,
        )
        .expect("open capsule");
    world
        .mint_stack(&alice, "crate-4669_stack", 1, 100, "test", None, None)
        .expect("case");
    world
        .mint_stack(&alice, "key-1385_stack", 1, 50, "test", None, None)
        .expect("key");
    world
        .open_containers(
            &alice,
            &engine::items::ContainerOpenRequest {
                sku: "crate-4669_stack".into(),
                qty: Some(1),
                all_possible: None,
            },
            now,
        )
        .expect("open case");
    let tu_inputs: Vec<String> = (0..10)
        .map(|_| mint_unique_item(&mut world, &alice, "skin-93c8e6d94f2a_fn_normal", 100))
        .collect();
    world
        .execute_trade_up(
            &alice,
            &engine::items::TradeUpRequest {
                instance_ids: tu_inputs,
            },
            now,
        )
        .expect("trade up");
    apply_stickers_to_new_skin(&mut world, &alice, 2, now);
    claim_chapter(&mut world, &alice, 3, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 4);

    // Chapter 4.
    exchange_trade_with(&mut world, &alice, "trade_desk", now);
    post_and_fulfill_wanted(&mut world, &bob, &alice, "sticker-34_stack", now);
    post_wanted_ad(&mut world, &alice, "sticker-34_stack", now);
    let nw_sku = high_value_sku(&world, 10);
    mint_unique_item(&mut world, &alice, &nw_sku, 100);
    world
        .refresh_profile_inventory_fvm(&alice)
        .expect("refresh fvm");
    engine::progression::quests::refresh_live_quests(&mut world, &alice, now);
    claim_chapter(&mut world, &alice, 4, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 5);

    // Chapter 5: large market trade for volume + trade counts + buybacks + exchange.
    let big_sku = high_value_sku(&world, 0);
    let big_id = mint_unique_item(&mut world, &alice, &big_sku, 100);
    let bob_buy = engine::market::requests::OrderRequest {
        kind: "limit".into(),
        side: "buy".into(),
        sku: big_sku.clone(),
        price_cents: Some(30_000),
        qty: 1,
        ..Default::default()
    };
    world.place_order(&bob, &bob_buy, now).expect("bob bid");
    let alice_sell = engine::market::requests::OrderRequest {
        kind: "limit".into(),
        side: "sell".into(),
        sku: big_sku.clone(),
        price_cents: Some(30_000),
        qty: 1,
        instance_ids: Some(vec![big_id]),
        ..Default::default()
    };
    let fill = world
        .place_order(&alice, &alice_sell, now)
        .expect("big sale");
    assert_eq!(fill.trades.len(), 1);
    for _ in 0..4 {
        real_market_trade(&mut world, &alice, now);
    }
    for index in 4..=5 {
        let sku = high_value_sku(&world, index);
        buyback_unique_profitable(&mut world, &alice, &sku, 600, now);
    }
    exchange_trade_with(&mut world, &alice, "trade_desk", now);
    claim_chapter(&mut world, &alice, 5, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 6);

    // Chapter 6: article, active world event trades, prediction hook, daily quest.
    world.record_article_read(&alice, "newsroom_headlines", false);
    world.set_active_event_kinds(&["major".to_string()]);
    real_market_trade(&mut world, &alice, now);
    real_market_trade(&mut world, &alice, now);
    world.clear_active_event_kinds();
    world.record_prediction_trade(&alice, 2);
    let daily9 = world
        .quest_views(&alice)
        .into_iter()
        .find(|quest| quest.id == "daily_9")
        .expect("daily_9 offered");
    assert_eq!(daily9.status, "available");
    world
        .accept_quest(&alice, "daily_9", now)
        .expect("accept daily_9");
    let sku2 = vault_stack_sku(&world, 2);
    vault_promo_purchase(&mut world, &alice, &sku2, now);
    assert_eq!(
        world.quest_view(&alice, "daily_9").map(|q| q.status),
        Some("completed".to_string())
    );
    let daily_claim = world
        .claim_quest(&alice, "daily_9", now)
        .expect("claim daily_9");
    assert_eq!(daily_claim.quest.status, "claimed");
    claim_chapter(&mut world, &alice, 6, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 7);

    // Chapter 7: cipher exchange + quiet trades.
    contacts_api::unlock_contact(&mut world, &alice, ContactId::CipherNowak, "test", now);
    exchange_trade_with(&mut world, &alice, "contact_cipher_nowak", now);
    quiet_bid_trades(&mut world, &alice, 3, now);
    claim_chapter(&mut world, &alice, 7, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 8);

    // Chapter 8: float share holdings + realized profit.
    for _ in 0..25 {
        let sku = "skin-93c8e6d94f2a_fn_normal";
        mint_unique_item(&mut world, &alice, sku, 100);
    }
    world
        .refresh_profile_inventory_fvm(&alice)
        .expect("refresh fvm");
    engine::progression::quests::refresh_live_quests(&mut world, &alice, now);
    let sku8 = high_value_sku(&world, 6);
    buyback_unique_profitable(&mut world, &alice, &sku8, 3_500, now);
    claim_chapter(&mut world, &alice, 8, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 9);

    // Reset daily intake quotas before the Armory and liquidation chapter.
    let day28 = T0 + 28 * DAY;
    jump_to_boundary_and_tick(&mut world, day28);
    now = world.world_time_ms;
    engine::progression::quests::ensure_auto_quests(&mut world, &alice, now);

    // Chapter 9: real Armory pass/XP/redemption and armory-sourced profit.
    // Five passes (the max active) fund multiple copies of one stackable offer
    // within its per-profile limit; the merged stack is boosted and sold once
    // so realized profit clears the $20 objective.
    for _ in 0..5 {
        armory::buy_armory_pass(&mut world, &alice, now).expect("armory pass");
    }
    armory::earn_profile_xp(&mut world, &alice, "quest", 5_000, now);
    let rotation = armory::current_rotation_index(&world);
    let offer = armory::armory_offers(&world, rotation)
        .into_iter()
        .filter(|offer| offer.stackable && offer.cost_credits <= 40)
        .max_by_key(|offer| world.sku_fvm_cents(&offer.sku))
        .expect("affordable stackable armory offer");
    let credits = world.armory_credits_for(&alice);
    let copies = u64::try_from(credits)
        .unwrap_or(0)
        .checked_div(offer.cost_credits.max(1))
        .unwrap_or(0)
        .clamp(1, offer.profile_limit.max(1));
    assert!(
        copies >= 6,
        "amortized chapter fixture needs enough armory copies: {copies} (credits {credits}, cost {}, limit {})",
        offer.cost_credits,
        offer.profile_limit
    );
    let mut redeemed = None;
    for _ in 0..copies {
        redeemed = Some(
            armory::redeem_armory_offer(&mut world, &alice, &offer.id, now).expect("armory redeem"),
        );
    }
    let redeemed = redeemed.expect("armory redemptions");
    world.advance_ticks(80);
    now = world.world_time_ms;
    let stack = world
        .inventory
        .stacks
        .get(
            redeemed
                .redemption
                .stack_id
                .as_deref()
                .expect("armory stack"),
        )
        .cloned()
        .expect("armory stack");
    assert_eq!(
        stack.qty, copies,
        "repeated redemptions merge into one stack"
    );
    assert_eq!(stack.effective_origin_source(), "armory");
    let armory_basis = stack.cost_basis_total_cents;
    let armory_request = engine::vault::BuybackRequest {
        items: vec![engine::vault::BuybackLineRequest {
            instance_id: None,
            sku: Some(stack.sku.clone()),
            qty: Some(stack.qty),
            stack_id: None,
        }],
    };
    boost_until_profit(&mut world, &alice, &armory_request, armory_basis, 2_000, 60);
    let armory_sale = world
        .preview_buyback(&alice, &armory_request)
        .expect("armory buyback preview");
    assert!(
        armory_sale.total_cents - armory_basis >= 2_000,
        "armory sale profit {} < 2000 (basis {}, sale {})",
        armory_sale.total_cents - armory_basis,
        armory_basis,
        armory_sale.total_cents
    );
    world
        .execute_buyback(&alice, &armory_request, now)
        .expect("armory buyback");
    claim_chapter(&mut world, &alice, 9, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 10);

    // Chapter 10: containers, four stickers, sticker trades, legendary sticker.
    for i in 0..3 {
        if i == 0 {
            world
                .mint_stack(&alice, "crate-4090_stack", 3, 100, "test", None, None)
                .expect("capsules");
        }
        world
            .open_containers(
                &alice,
                &engine::items::ContainerOpenRequest {
                    sku: "crate-4090_stack".into(),
                    qty: Some(1),
                    all_possible: None,
                },
                now,
            )
            .expect("open capsule");
    }
    apply_stickers_to_new_skin(&mut world, &alice, 4, now);
    for _ in 0..3 {
        real_market_trade(&mut world, &alice, now);
    }
    world
        .mint_stack(&alice, "sticker-357_stack", 1, 50, "test", None, None)
        .expect("legendary sticker");
    world
        .refresh_profile_inventory_fvm(&alice)
        .expect("refresh fvm");
    engine::progression::quests::refresh_live_quests(&mut world, &alice, now);
    claim_chapter(&mut world, &alice, 10, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 11);

    // Chapter 11: witnessed bankruptcy, liquidation lot buys and profit.
    contacts_api::unlock_contact(&mut world, &alice, ContactId::EliasWard, "test", now);
    contacts_api::grant_trust_xp(&mut world, &alice, ContactId::EliasWard, 1_000, "test", now);
    assert_eq!(world.contact_level(&alice, ContactId::EliasWard).0, 2);
    world.record_event_witness(&alice, "bankruptcy_wave");
    let firm = "bot_failed_firm";
    let liq_sku1 = high_value_sku(&world, 8);
    let first_id = buy_liquidation_lot(&mut world, firm, &alice, &liq_sku1, now);
    world.advance_ticks(10);
    now = world.world_time_ms;
    let first_basis = world
        .inventory
        .instances
        .get(&first_id)
        .expect("liquidation item")
        .cost_basis_cents;
    let liq_request = engine::vault::BuybackRequest {
        items: vec![engine::vault::BuybackLineRequest {
            instance_id: Some(first_id),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    boost_until_profit(&mut world, &alice, &liq_request, first_basis, 2_500, 60);
    let liq_preview = world
        .preview_buyback(&alice, &liq_request)
        .expect("liquidation buyback preview");
    assert!(liq_preview.total_cents - first_basis >= 2_500);
    world
        .execute_buyback(&alice, &liq_request, now)
        .expect("liquidation buyback");
    let liq_sku2 = high_value_sku(&world, 9);
    buy_liquidation_lot(&mut world, firm, &alice, &liq_sku2, now);
    claim_chapter(&mut world, &alice, 11, now);
    let progress = paths::campaign_progress(&world, &alice);
    assert_eq!(progress.current_chapter, 12);
    assert!(progress.paths_unlocked);
}

#[test]
fn sticker_increment_uses_applied_qty_and_unlock_rewards_are_not_readded() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    activate_quest_record(&mut world, &alice, "camp_3_4");
    activate_quest_record(&mut world, &alice, "camp_10_2");
    let skin_id = world
        .mint_instance(
            &alice,
            "skin-24736fc09703_fn_normal",
            100_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            300,
            "test",
            None,
            None,
        )
        .expect("skin");
    world
        .mint_stack(&alice, "sticker-34_stack", 8, 50, "test", None, None)
        .expect("stickers");
    // Three stickers are filtered out; the fourth matches min_sticker_count=4
    // and must increment by the applied quantity (1), not total sticker_count.
    for qty in [3u64, 1] {
        world
            .apply_sticker_craft(
                &alice,
                &skin_id,
                &engine::items::StickerCraftRequest {
                    stickers: vec![engine::items::StickerLineRequest {
                        sku: "sticker-34_stack".to_string(),
                        qty,
                    }],
                },
                T0,
            )
            .expect("apply");
    }
    let filtered = world.quest_view(&alice, "camp_10_2").expect("camp_10_2");
    assert_eq!(
        filtered.objectives[0].current_count, 1,
        "no sticker overcount"
    );
    assert_eq!(filtered.status, "active");
    apply_stickers_to_new_skin(&mut world, &alice, 4, T0);
    let filtered = world.quest_view(&alice, "camp_10_2").expect("camp_10_2");
    assert_eq!(filtered.objectives[0].current_count, 5);
    assert_eq!(filtered.status, "completed");
    let unfiltered = world.quest_view(&alice, "camp_3_4").expect("camp_3_4");
    assert_eq!(unfiltered.status, "completed");

    contacts_api::unlock_contact(&mut world, &alice, ContactId::MinaPark, "test", T0);
    let rewards_def = [domain::content::RewardDef {
        kind: "unlock_contact".to_string(),
        contact: Some("mina_park".to_string()),
        ..Default::default()
    }];
    for _ in 0..2 {
        let summary = rewards::apply_rewards(
            &mut world,
            &alice,
            "repeat_unlock",
            &rewards_def,
            "quest",
            T0,
        )
        .expect("apply rewards");
        assert!(summary.unlocked_contacts.is_empty());
    }
    assert_eq!(
        rewards::xp_event_type_for_category("daily", None),
        "contract"
    );
    assert_eq!(
        rewards::xp_event_type_for_category("contact", Some("daily")),
        "contract"
    );
    assert_eq!(
        rewards::xp_event_type_for_category("campaign", None),
        "quest"
    );
}
