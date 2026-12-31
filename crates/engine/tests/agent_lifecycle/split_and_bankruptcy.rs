//! Retired rivals, bankruptcy archival, and split-off capital transfers.

use domain::enums::Difficulty;
use engine::economy::money_supply;
use engine::market::requests::OrderRequest;
use engine::sim::bots::{AgentDirectoryQuery, AgentStatus, BotFirm};

use super::support::{
    T0, assert_conserved, enabled_world, first_active_generated, small_enabled_config, tape_print,
};

#[test]
fn retired_rival_is_replaced_and_old_refs_resolve_via_archive() {
    let (mut world, _catalog, _content) = enabled_world(730, small_enabled_config);
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let before = world.ensure_rivals_for_profile(&alice, T0);
    assert!(!before.is_empty());
    let old = before[0].firm_id.clone();
    let old_bot = world
        .bots
        .bots
        .get(&old)
        .cloned()
        .unwrap_or_else(|| panic!("assigned rival {old} is an active registered agent"));
    let old_actor = old_bot.actor_id.clone();
    let old_name = old_bot.name.clone();
    // A public print referencing the soon-to-be-retired rival.
    let _ = world.record_tape_print(tape_print(&old_actor, "vault_retail", 9_000));

    assert!(world.retire_agent(&old, T0 + 5_000));
    assert!(!world.bots.bots.contains_key(&old));
    assert_eq!(
        world.former_agent(&old).map(|former| former.status),
        Some(AgentStatus::Retired)
    );
    assert_eq!(
        world.agent_account(&old).map(|account| account.status),
        Some(AgentStatus::Retired)
    );
    assert!(world.firm_actor_is_inactive(&old_actor));
    assert!(
        world.firm_actor_is_inactive(&format!("firm_{old}")),
        "alias-insensitive inactive guard"
    );
    assert_eq!(world.firm_id_for_actor_alias(&old_actor), Some(old.clone()));
    assert_eq!(
        engine::economy::public_actor_label(&world, &old_actor),
        old_name
    );

    // Old rival refs remain resolvable through the archive.
    let old_profile = world
        .rival_profile_view(&old, T0 + 6_000)
        .expect("archived rival profile resolves");
    assert_eq!(old_profile.firm.firm_id, old);
    assert_eq!(old_profile.firm.name, old_name);
    assert_eq!(old_profile.firm.status, "retired");
    assert_eq!(old_profile.firm.public_prints, 1);
    let ledger = world.compute_rivalry_ledger(&alice, &old);
    assert_eq!(ledger.rival_id, old);
    let public = world
        .agent_public_profile(&old, T0 + 6_000)
        .expect("archived public agent profile");
    assert_eq!(public.status, "retired");
    assert!(public.is_former);
    let directory = world.agent_directory(&AgentDirectoryQuery {
        query: None,
        archetype: None,
        status: Some("retired".to_string()),
        limit: 100,
        cursor: None,
    });
    assert!(directory.items.iter().any(|item| item.id == old));

    // Rival assignment reassigns to a distinct active agent.
    let after = world.ensure_rivals_for_profile(&alice, T0 + 7_000);
    assert!(!after.is_empty());
    assert!(after.iter().all(|assignment| assignment.firm_id != old));
    for assignment in &after {
        assert!(
            world
                .bots
                .bots
                .get(&assignment.firm_id)
                .is_some_and(engine::sim::bots::BotFirm::is_active)
        );
    }
    assert_conserved(&mut world, "retired rival");
}

#[test]
fn bankrupt_agent_archives_and_conserves_money_and_supply() {
    let (mut world, _catalog, _content) = enabled_world(730, small_enabled_config);
    let bot = first_active_generated(&world, "firm_");
    let firm_id = bot.id.clone();
    let actor = bot.actor_id.clone();
    let sku = bot
        .focus_skus
        .iter()
        .find(|sku| world.is_sku_tradable(sku))
        .cloned()
        .unwrap_or_else(|| world.market.seeds.keys().next().cloned().expect("sku"));
    let _ = world
        .place_order(
            &actor,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku,
                price_cents: Some(1),
                qty: 1,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("resting order");

    assert!(world.bankrupt_agent(&firm_id, T0 + 500));
    assert!(!world.bots.bots.contains_key(&firm_id));
    assert_eq!(
        world.former_agent(&firm_id).map(|former| former.status),
        Some(AgentStatus::Bankrupt)
    );
    assert!(world.firm_actor_is_inactive(&actor));
    assert_eq!(
        world
            .agent_public_profile(&firm_id, T0 + 600)
            .map(|profile| profile.status),
        Some("bankrupt".to_string())
    );
    assert!(world.leagues.bankrupt_firms.contains(&firm_id));
    assert!(
        world
            .world_events
            .obituaries
            .iter()
            .any(|obituary| obituary.firm_id == firm_id)
    );
    assert_conserved(&mut world, "bankrupt agent");
}

#[test]
fn split_off_transfers_tracked_capital_and_inventory() {
    let (mut world, _catalog, _content) = enabled_world(730, small_enabled_config);
    let parent = first_active_generated(&world, "firm_");
    let parent_id = parent.id.clone();
    let parent_actor = parent.actor_id.clone();
    let (market_before, vault_before) = world.bot_balances_cents(&parent_actor);
    let parent_instances: Vec<String> = world
        .owned_instances(&parent_actor)
        .into_iter()
        .map(|instance| instance.id.clone())
        .collect();
    let parent_stacks: Vec<(String, u64)> = world
        .owned_stacks(&parent_actor)
        .into_iter()
        .map(|stack| (stack.id.clone(), stack.qty))
        .collect();
    let supply_before = money_supply(&world);
    let parent_external_before = world
        .bots
        .bots
        .get(&parent_id)
        .expect("parent")
        .external_inflow_cents;

    let child_id = world
        .split_off_agent(&parent_id, T0 + 2_000)
        .expect("split-off child");
    let child = world
        .bots
        .bots
        .get(&child_id)
        .expect("child active")
        .clone();
    assert!(child.is_active());
    assert_eq!(child.parent_firm_id.as_deref(), Some(parent_id.as_str()));
    assert_ne!(child.actor_id, parent_actor);
    assert!(world.venue_accounts.accounts.contains_key(&child.actor_id));
    assert!(child.id.starts_with("firm_"));
    assert!(!child.bio.is_empty());
    assert!(!child.strategy_traits.is_empty());
    assert!(child.home_categories.len() <= 2);

    let (market_after, vault_after) = world.bot_balances_cents(&parent_actor);
    let (child_market, child_vault) = world.bot_balances_cents(&child.actor_id);
    assert!(market_after < market_before || vault_after < vault_before);
    assert_eq!(
        market_after.saturating_add(child_market),
        market_before,
        "Market cash transfer conserved"
    );
    assert_eq!(
        vault_after.saturating_add(child_vault),
        vault_before,
        "Vault cash transfer conserved"
    );

    let child_instances = world.owned_instances(&child.actor_id).len();
    let child_stacks = world.owned_stacks(&child.actor_id).len();
    if !parent_instances.is_empty() {
        assert!(child_instances > 0, "some unique inventory transferred");
    }
    if !parent_stacks.is_empty() {
        assert!(child_stacks > 0, "some stack inventory transferred");
    }
    let child_external = child.external_inflow_cents;
    let parent_external_after = world
        .bots
        .bots
        .get(&parent_id)
        .expect("parent")
        .external_inflow_cents;
    assert!(child_external > 0);
    assert_eq!(
        parent_external_after.saturating_add(child_external),
        parent_external_before,
        "capital basis reallocated, not externally minted"
    );

    let supply_after = money_supply(&world);
    assert_eq!(supply_after.total_cents, supply_before.total_cents);
    assert_eq!(
        supply_after.external_net_inflow_cents,
        supply_before.external_net_inflow_cents
    );
    assert_conserved(&mut world, "split-off");
    let profile = world
        .agent_public_profile(&child_id, T0 + 2_500)
        .expect("child profile");
    assert_eq!(profile.status, "active");
}

#[test]
fn bankrupt_rival_is_reassigned_immediately_and_old_refs_resolve() {
    let (mut world, _catalog, _content) = enabled_world(730, small_enabled_config);
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let before = world.ensure_rivals_for_profile(&alice, T0);
    assert!(!before.is_empty());
    let old = before[0].firm_id.clone();
    let old_actor = world
        .bots
        .bots
        .get(&old)
        .expect("active rival")
        .actor_id
        .clone();
    let before_count = before.len();
    assert!(world.bankrupt_agent(&old, T0 + 1_000));
    assert!(!world.bots.bots.contains_key(&old));
    assert_eq!(
        world.former_agent(&old).map(|former| former.status),
        Some(AgentStatus::Bankrupt)
    );
    let after = world
        .leagues
        .rival_assignments
        .get(&alice)
        .cloned()
        .expect("assignments present immediately after bankruptcy");
    assert_eq!(
        after.len(),
        before_count,
        "bankrupt rival slot is immediately replaced"
    );
    assert!(after.iter().all(|assignment| assignment.firm_id != old));
    for assignment in &after {
        assert!(
            world
                .bots
                .bots
                .get(&assignment.firm_id)
                .is_some_and(BotFirm::is_active),
            "replacement rival is active"
        );
    }
    let old_profile = world
        .rival_profile_view(&old, T0 + 2_000)
        .expect("old bankrupt rival ref resolves via archive");
    assert_eq!(old_profile.firm.status, "bankrupt");
    assert_eq!(world.firm_actor_id(&old), Some(old_actor.clone()));
    assert!(world.firm_actor_is_inactive(&old_actor));
}
