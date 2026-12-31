//! Armory pass/XP/rotation/redemption and bot quotas, world event filters,
//! source-filtered objectives, OTC trade objectives and sticker increments.

use domain::enums::{ContactId, Difficulty, LockKind, LockScope, ObjectiveKind, Wallet};
use engine::WorldError;
use engine::progression::armory::{self, armory_offers};
use engine::progression::contacts as contacts_api;
use engine::progression::events::ProgressEvent;
use engine::progression::quests::rewards;
use engine::progression::state::QuestStatus;
use engine::progression::time::rotation_index;

use super::support::*;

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
