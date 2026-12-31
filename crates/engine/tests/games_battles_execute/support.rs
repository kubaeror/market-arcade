//! Shared fixtures, constants and helpers for battle execution integration tests.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use domain::games::{GamesArtifact, parse_games_artifact};
use domain::pricebook::{PriceBook, parse_pricebook};
use engine::games::{BattleRequest, BattleResult, GamePreferencesPatch};
use engine::progression::time::{DAY_MS, week_index};
use engine::sim::bots::BotFirm;
use engine::vault::IntakeState;
use engine::venues::ActorVenueAccount;
use engine::world::World;
use serde_json::json;

use crate::common;

pub(super) const T0: i64 = 10 * DAY_MS;
pub(super) const CHEAP_CASE: &str = "gcase_0072";
pub(super) const STANDARD_CASE: &str = "gcase_0015";
pub(super) const COINFLIP_STACK_CASE: &str = "gcase_0087";
pub(super) const SPRING_CASE: &str = "gcase_0025";
pub(super) const SUMMER_CASE: &str = "gcase_0030";
pub(super) const EVENT_CASE: &str = "gcase_0029";

type FullData = (Catalog, ContentBundle, PriceBook, GamesArtifact);

fn full_data() -> &'static FullData {
    static FULL: OnceLock<FullData> = OnceLock::new();
    FULL.get_or_init(|| {
        let dir = common::repository_data_dir();
        let catalog_text =
            std::fs::read_to_string(dir.join("catalog.json")).expect("read full catalog.json");
        let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
        let (_, content) = common::load_catalog_and_content(&dir);
        let pricebook_text =
            std::fs::read_to_string(dir.join("pricebook.json")).expect("read full pricebook.json");
        let book = parse_pricebook(&pricebook_text).expect("full pricebook parses");
        let games_text =
            std::fs::read_to_string(dir.join("games.json")).expect("read full games.json");
        let artifact = parse_games_artifact(&games_text).expect("games artifact parses");
        (catalog, content, book, artifact)
    })
}

pub(super) fn full_world_at(now_ms: i64) -> (World, String) {
    let (catalog, content, book, artifact) = full_data();
    let sha = "a".repeat(64);
    let mut content = content.clone();
    content.config.simulation.population.enabled = false;
    let config = content.config.clone();
    let (mut world, _) = engine::world::initialize_new_world_with_pricebook(
        catalog,
        &content,
        &config,
        730,
        now_ms,
        Some((book, &sha)),
    )
    .expect("full world initializes");
    world
        .attach_games_catalog(artifact.clone())
        .expect("games catalog attaches");
    let profile = world
        .create_profile("Battle Exec Tester", Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    (world, profile)
}

pub(super) fn clear_events(world: &mut World) {
    let now = world.world_time_ms;
    world.world_events.active_booms.clear();
    for event in &mut world.world_events.events {
        if event.end_at_ms > now {
            event.end_at_ms = now;
        }
    }
    world.world_events.boom_history.clear();
}

pub(super) fn ensure_test_bots(world: &mut World, now_ms: i64) {
    world.ensure_bots_initialized(now_ms);
    assert!(world.bots.initialized);
    assert!(
        world
            .bots
            .bots
            .values()
            .any(|bot| bot.is_active() && !bot.is_analyst),
        "seeded bot ecosystem must include active non-analyst firms"
    );
}

pub(super) fn battle_world(now_ms: i64) -> (World, String) {
    let (mut world, profile) = full_world_at(now_ms);
    clear_events(&mut world);
    ensure_test_bots(&mut world, now_ms);
    (world, profile)
}

pub(super) fn case_fee(world: &World, case_ids: &[&str]) -> i64 {
    case_ids
        .iter()
        .map(|case_id| {
            world
                .games_catalog
                .case(case_id)
                .unwrap_or_else(|| panic!("case {case_id} exists"))
                .price_cents
        })
        .sum()
}

pub(super) fn prepare_case_buyback(world: &mut World, case_id: &str) {
    let skus: Vec<String> = world
        .games_catalog
        .case(case_id)
        .expect("case exists")
        .drop_table
        .iter()
        .map(|entry| entry.sku.clone())
        .collect();
    for sku in &skus {
        world.vault.stock_units.insert(sku.clone(), 0);
        if let Some(state) = world.vault.skus.get_mut(sku) {
            state.intake_state = IntakeState::Open;
            state.state_since_ms = world.world_time_ms;
        }
        let category = world
            .catalog
            .sku(sku)
            .map_or_else(String::new, |meta| meta.category.clone());
        let _ = world.refresh_vault_category_state(&category);
    }
    world.vault.house.treasury.reserve_cents =
        world.vault.house.treasury.reserve_cents.max(20_000_000);
}

pub(super) fn set_auto_sell_threshold(world: &mut World, profile: &str, threshold: Option<i64>) {
    world
        .update_game_preferences(
            profile,
            &GamePreferencesPatch {
                auto_sell_threshold_cents: Some(threshold),
                ..GamePreferencesPatch::default()
            },
        )
        .expect("preference updates");
}

pub(super) fn profile_owns_outcome(
    world: &World,
    profile: &str,
    outcome: &engine::games::BattleOutcomeWire,
) -> bool {
    match outcome.outcome.kind {
        engine::games::OutcomeKind::Instance => world
            .inventory
            .instances
            .get(&outcome.outcome.item_id)
            .is_some_and(|instance| instance.owner_id == profile),
        engine::games::OutcomeKind::Stack => world
            .inventory
            .stacks
            .get(&outcome.outcome.item_id)
            .is_some_and(|stack| stack.owner_id == profile),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn insert_bot(
    world: &mut World,
    firm_id: &str,
    actor_id: &str,
    status: &str,
    is_analyst: bool,
    vault_cents: i64,
    weekly_budget_cents: i64,
    weekly_spent_cents: i64,
    week_index_value: u64,
) {
    world.bots.bots.insert(
        firm_id.to_string(),
        BotFirm {
            id: firm_id.to_string(),
            actor_id: actor_id.to_string(),
            name: format!("Firm {firm_id}"),
            archetype: if is_analyst {
                "analyst".to_string()
            } else {
                "flipper".to_string()
            },
            initials: "FB".to_string(),
            avatar_color: "#123456".to_string(),
            status: status.to_string(),
            weekly_budget_cents,
            weekly_budget_overridden: true,
            weekly_spent_cents,
            week_index: week_index_value,
            is_analyst,
            ..BotFirm::default()
        },
    );
    world.venue_accounts.accounts.insert(
        actor_id.to_string(),
        ActorVenueAccount {
            market_cents: 0,
            vault_cents,
        },
    );
}

pub(super) fn install_single_bot(
    world: &mut World,
    vault_cents: i64,
    weekly_budget_cents: i64,
) -> (String, String) {
    world.bots.bots.clear();
    let firm_id = "firm_exec_solo".to_string();
    let actor_id = "bot_exec_solo".to_string();
    let current_week = week_index(world.world_time_ms);
    insert_bot(
        world,
        &firm_id,
        &actor_id,
        "active",
        false,
        vault_cents,
        weekly_budget_cents,
        0,
        current_week,
    );
    (firm_id, actor_id)
}

pub(super) fn install_manual_bots(
    world: &mut World,
    count: usize,
    vault_cents: i64,
    weekly_budget_cents: i64,
) -> Vec<(String, String)> {
    world.bots.bots.clear();
    let current_week = week_index(world.world_time_ms);
    let mut bots = Vec::with_capacity(count);
    for index in 0..count {
        let firm_id = format!("firm_exec_{index}");
        let actor_id = format!("bot_exec_{index}");
        insert_bot(
            world,
            &firm_id,
            &actor_id,
            "active",
            false,
            vault_cents,
            weekly_budget_cents,
            0,
            current_week,
        );
        bots.push((firm_id, actor_id));
    }
    bots
}

pub(super) fn snapshot_bytes(world: &World) -> Vec<u8> {
    serde_json::to_vec(world).expect("world snapshot serializes")
}

pub(super) fn owned_item_ids(world: &World, actor_id: &str) -> BTreeSet<String> {
    world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == actor_id)
        .map(|instance| instance.id.clone())
        .chain(
            world
                .inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == actor_id)
                .map(|stack| stack.id.clone()),
        )
        .collect()
}

pub(super) fn game_battle_item_bases(world: &World, actor_id: &str) -> Vec<(String, i64)> {
    let mut items: Vec<(String, i64)> = Vec::new();
    for instance in world.inventory.instances.values() {
        if instance.owner_id == actor_id && instance.source == "game_battle" {
            items.push((instance.id.clone(), instance.cost_basis_cents));
        }
    }
    for stack in world.inventory.stacks.values() {
        if stack.owner_id == actor_id && stack.source == "game_battle" {
            items.push((stack.id.clone(), stack.cost_basis_total_cents));
        }
    }
    items.sort_by(|left, right| left.0.cmp(&right.0));
    items
}

pub(super) fn item_basis(world: &World, item_id: &str) -> i64 {
    if let Some(instance) = world.inventory.instances.get(item_id) {
        return instance.cost_basis_cents;
    }
    if let Some(stack) = world.inventory.stacks.get(item_id) {
        return stack.cost_basis_total_cents;
    }
    panic!("minted item {item_id} exists");
}

pub(super) fn expected_battle_basis(entry_fee_cents: i64, outcome_values: &[i64]) -> Vec<i64> {
    let count = outcome_values.len();
    if count == 0 {
        return Vec::new();
    }
    let fee = i128::from(entry_fee_cents.max(0));
    let values: Vec<i128> = outcome_values
        .iter()
        .map(|value| i128::from((*value).max(0)))
        .collect();
    let total: i128 = values.iter().copied().sum();
    if total <= 0 {
        let mut bases = vec![0_i64; count];
        bases[0] = entry_fee_cents;
        return bases;
    }
    if fee == 0 {
        return vec![0_i64; count];
    }
    let mut bases = Vec::with_capacity(count);
    let mut remainders = Vec::with_capacity(count);
    let mut assigned = 0_i128;
    for (index, value) in values.into_iter().enumerate() {
        let product = fee * value;
        let base = product / total;
        let remainder = product % total;
        bases.push(base);
        remainders.push((remainder, index));
        assigned += base;
    }
    let leftover = fee - assigned;
    remainders.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    for (_, index) in remainders
        .into_iter()
        .take(usize::try_from(leftover.max(0)).unwrap_or(0))
    {
        bases[index] += 1;
    }
    bases
        .into_iter()
        .map(|base| i64::try_from(base).expect("basis fits i64"))
        .collect()
}

pub(super) fn find_seed_until<F>(
    base: &World,
    profile_id: &str,
    request: &BattleRequest,
    now_ms: i64,
    mut predicate: F,
) -> (World, BattleResult)
where
    F: FnMut(&BattleResult) -> bool,
{
    for attempt in 0..=256_u64 {
        let mut candidate = base.clone();
        candidate.seed = base.seed.wrapping_add(attempt);
        let result = candidate
            .execute_case_battle(profile_id, request, now_ms)
            .expect("battle executes");
        if predicate(&result) {
            return (candidate, result);
        }
    }
    panic!("no seed found for battle outcome predicate");
}

pub(super) fn event_world_event(
    kind: &str,
    start_at_ms: i64,
    end_at_ms: i64,
) -> engine::world_events::WorldEvent {
    serde_json::from_value(json!({
        "id": format!("evt_battle_{kind}"),
        "template_id": format!("tmpl_{kind}"),
        "kind": kind,
        "name": "Battle Event",
        "tier": "world",
        "source": "manual",
        "start_at_ms": start_at_ms,
        "end_at_ms": end_at_ms,
        "announced_at_ms": start_at_ms,
    }))
    .expect("world event decodes")
}

pub(super) fn assert_minted_winner_items(
    world: &World,
    winner_actor_id: &str,
    result: &BattleResult,
) -> Vec<i64> {
    let mut values = Vec::new();
    let mut basis_sum = 0_i64;
    for seat in &result.seats {
        for battle_outcome in &seat.outcomes {
            let outcome = &battle_outcome.outcome;
            values.push(outcome.estimated_value_cents);
            if let Some(instance) = world.inventory.instances.get(&outcome.item_id) {
                assert_eq!(instance.owner_id, winner_actor_id);
                assert_eq!(instance.sku, outcome.sku);
                assert_eq!(instance.source, "game_battle");
                assert!(
                    instance
                        .unlock_at_ms
                        .is_none_or(|until| until <= world.world_time_ms),
                    "minted instance must be unlocked"
                );
                assert!(instance.lock_kind.is_none());
                assert!(!instance.promo_purchase);
                assert!(instance.stickers.is_empty());
                for entry in &instance.provenance.entries {
                    assert_eq!(entry.kind, "game_battle");
                    assert!(entry.note.contains(winner_actor_id));
                    assert!(entry.note.contains(result.mode.as_str()));
                }
                basis_sum = basis_sum.saturating_add(instance.cost_basis_cents);
            } else if let Some(stack) = world.inventory.stacks.get(&outcome.item_id) {
                assert_eq!(stack.owner_id, winner_actor_id);
                assert_eq!(stack.sku, outcome.sku);
                assert_eq!(stack.source, "game_battle");
                assert_eq!(stack.qty, 1);
                assert!(
                    stack
                        .unlock_at_ms
                        .is_none_or(|until| until <= world.world_time_ms),
                    "minted stack must be unlocked"
                );
                assert!(stack.lock_kind.is_none());
                assert!(!stack.promo_purchase);
                basis_sum = basis_sum.saturating_add(stack.cost_basis_total_cents);
            } else {
                panic!("outcome item {} exists in inventory", outcome.item_id);
            }
        }
    }
    assert_eq!(basis_sum, result.entry_fee_cents);
    values
}

pub(super) fn selected_actor_id(result: &BattleResult, seat_index: u8) -> &str {
    &result.seats[usize::from(seat_index)].actor_id
}

pub(super) fn base_check_case_available(world: &World, case_id: &str) {
    let case = world.games_catalog.case(case_id).expect("case exists");
    let availability = world.games_catalog.case_availability(world, case);
    assert!(availability.available, "case {case_id} should be available");
}
