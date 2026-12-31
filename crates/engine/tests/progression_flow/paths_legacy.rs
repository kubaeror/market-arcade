//! Path declaration, legacy contract unlocks and repeatable legacy quests.

use domain::enums::{ContactId, ObjectiveKind};
use engine::WorldError;
use engine::progression::contacts as contacts_api;
use engine::progression::events::ProgressEvent;
use engine::progression::paths;
use engine::progression::state::QuestStatus;

use super::support::*;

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
