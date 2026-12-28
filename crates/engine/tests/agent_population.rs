//! Task T28: procedural agent identity generator and deterministic 1k/2k
//! population bands using staged `SimulationConfig` population settings.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use domain::content::config::{GameConfig, SimulationConfig};
use engine::economy::money_supply;
use engine::sim::bots::{
    GeneratedIdentity, generate_agent_identity, population_targets, try_population_targets,
};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const LEGACY_VENUE_BOTS: [&str; 4] = ["bot_collector", "bot_flipper", "bot_whale", "bot_sniper"];
const STRESS_TIMEOUT: Duration = Duration::from_secs(90);

fn canonical_bands() -> BTreeMap<String, usize> {
    [
        ("market_maker", 100),
        ("flipper", 220),
        ("sniper", 120),
        ("collector_fund", 90),
        ("whale", 50),
        ("unboxer_alchemist", 120),
        ("casual_cohort", 250),
        ("analyst", 50),
    ]
    .into_iter()
    .map(|(archetype, count)| (archetype.to_string(), count))
    .collect()
}

fn load_world_with(
    data_dir: &std::path::Path,
    seed: u64,
    configure: impl FnOnce(&mut GameConfig),
) -> (
    World,
    domain::catalog::Catalog,
    domain::content::ContentBundle,
) {
    let (catalog, mut content) = common::load_catalog_and_content(data_dir);
    configure(&mut content.config);
    let config = content.config.clone();
    let world =
        engine::world::initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    (world, catalog, content)
}

fn enabled_curated_world(
    seed: u64,
) -> (
    World,
    domain::catalog::Catalog,
    domain::content::ContentBundle,
) {
    load_world_with(&common::curated_data_dir(), seed, |config| {
        config.simulation.population.enabled = true;
    })
}

fn small_uniform_bands(include_founders: bool) -> impl FnOnce(&mut GameConfig) {
    move |config: &mut GameConfig| {
        config.simulation.population.enabled = true;
        config.simulation.population.include_founders = include_founders;
        config.simulation.population.bands = [
            "market_maker",
            "flipper",
            "sniper",
            "collector_fund",
            "whale",
            "casual_cohort",
            "unboxer_alchemist",
            "analyst",
        ]
        .into_iter()
        .map(|archetype| (archetype.to_string(), 1_u32))
        .collect();
    }
}

fn generated_identity_projection(world: &World) -> BTreeMap<String, (String, String, String)> {
    world
        .bots
        .bots
        .values()
        .map(|bot| {
            (
                bot.id.clone(),
                (bot.name.clone(), bot.slug.clone(), bot.tagline.clone()),
            )
        })
        .collect()
}

fn assert_unique_population(world: &World, expected_total: usize) {
    assert_eq!(world.bots.active_count(), expected_total);
    assert_eq!(world.bots.bots.len(), expected_total);
    assert_eq!(world.agent_accounts().len(), expected_total);

    let mut ids = BTreeSet::new();
    let mut slugs = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut actors = BTreeSet::new();
    let mut account_ids = BTreeSet::new();
    for bot in world.bots.bots.values() {
        assert!(bot.is_active(), "bot {} must be active", bot.id);
        assert!(ids.insert(bot.id.clone()), "duplicate bot id {}", bot.id);
        assert!(
            slugs.insert(bot.slug.to_ascii_lowercase()),
            "duplicate slug {}",
            bot.slug
        );
        assert!(
            names.insert(bot.name.to_ascii_lowercase()),
            "duplicate name {}",
            bot.name
        );
        assert!(
            actors.insert(bot.actor_id.clone()),
            "duplicate actor {}",
            bot.actor_id
        );
        assert!(
            !LEGACY_VENUE_BOTS.contains(&bot.actor_id.as_str()),
            "bot {} reuses legacy actor {}",
            bot.id,
            bot.actor_id
        );
        let expected_actor = if bot.archetype == "analyst" || bot.is_analyst {
            format!("bot_analyst_{}", bot.id)
        } else {
            format!("bot_{}", bot.id)
        };
        assert_eq!(bot.actor_id, expected_actor);
        assert!(
            world.venue_accounts.accounts.contains_key(&bot.actor_id),
            "bot {} has isolated venue account",
            bot.id
        );
        let account = world.agent_account(&bot.id).expect("agent account");
        assert!(account_ids.insert(account.id.clone()));
        assert_eq!(account.actor_id, bot.actor_id);
        assert_eq!(world.firm_actor_id(&bot.id), Some(bot.actor_id.clone()));
        let (market, vault) = world.bot_balances_cents(&bot.actor_id);
        assert!(market >= 0 && vault >= 0);
        assert!(market.saturating_add(vault) > 0);
        assert_eq!(world.actor_cash(&bot.actor_id), market);
    }
    assert_eq!(ids.len(), expected_total);
    assert_eq!(slugs.len(), expected_total);
    assert_eq!(names.len(), expected_total);
    assert_eq!(actors.len(), expected_total);
    assert_eq!(account_ids.len(), expected_total);

    for legacy in LEGACY_VENUE_BOTS {
        assert!(world.venue_accounts.accounts.contains_key(legacy));
        assert!(!actors.contains(legacy));
    }
}

fn assert_supply_and_ledger(world: &mut World) {
    let supply = money_supply(world);
    assert_eq!(supply.conservation_residual_cents, 0);
    assert_eq!(supply.total_cents, supply.external_net_inflow_cents);

    let mut total_capital = 0_i64;
    let mut total_inventory_basis = 0_i64;
    for bot in world.bots.bots.values() {
        assert_eq!(bot.external_inflow_cents, bot.initial_capital_cents);
        total_capital = total_capital.saturating_add(bot.initial_capital_cents);
        for stack in world.owned_stacks(&bot.actor_id) {
            assert_eq!(stack.owner_id, bot.actor_id);
            total_inventory_basis =
                total_inventory_basis.saturating_add(stack.cost_basis_total_cents.max(0));
        }
        for instance in world.owned_instances(&bot.actor_id) {
            assert_eq!(instance.owner_id, bot.actor_id);
            total_inventory_basis =
                total_inventory_basis.saturating_add(instance.cost_basis_cents.max(0));
        }
    }
    assert_eq!(supply.minted_entrant_capital_cents, total_capital);
    assert_eq!(
        supply.minted_entrant_inventory_basis_cents,
        total_inventory_basis
    );

    world
        .validate_supply_ledger()
        .expect("T41a ledger reconciles");
    assert!(world.supply_ledger.total_minted_units() > 0);
    assert!(world.supply_ledger.total_live_unique_instances() > 0);
    assert_eq!(
        world.supply_ledger.total_live_units(),
        world
            .supply_ledger
            .total_minted_units()
            .saturating_sub(world.supply_ledger.total_burned_units())
    );
    let report = world
        .reconcile_supply_ledger_from_world()
        .expect("reconcile report");
    assert!(
        !report.changed,
        "fresh population ledger must already match"
    );
}

#[test]
fn enabled_1000_population_seeds_exact_bands_founders_and_isolated_accounts() {
    let (mut world, _catalog, content) = enabled_curated_world(730);
    assert!(world.profiles.is_empty(), "init must not require a profile");
    assert!(world.active_session.is_none());
    assert!(world.bots.initialized, "world init enabled population");

    assert_eq!(world.active_agent_band_counts(), canonical_bands());
    assert_unique_population(&world, 1_000);

    let founders = world.leagues.content.firms.clone();
    let analysts = world.leagues.content.analysts.clone();
    assert_eq!(founders.len(), 28);
    assert_eq!(analysts.len(), 6);
    assert_eq!(
        world
            .bots
            .bots
            .values()
            .filter(|bot| !bot.id.starts_with("firm_"))
            .count(),
        founders.len() + analysts.len()
    );

    for firm in &founders {
        let bot = world
            .bots
            .bots
            .get(&firm.id)
            .unwrap_or_else(|| panic!("founder {} preserved", firm.id));
        assert_eq!(bot.name, firm.name);
        assert_eq!(bot.archetype, firm.archetype);
        assert_eq!(bot.initials, firm.initials);
        assert_eq!(bot.avatar_color, firm.avatar_color);
        assert_eq!(bot.home_categories, firm.home_categories);
        assert_eq!(bot.risk_profile, firm.risk_profile);
        assert_eq!(bot.capital_tier, firm.capital_tier.max(1));
        assert_eq!(bot.actor_id, format!("bot_{}", firm.id));
        assert!(!bot.id.starts_with("firm_"));
    }
    for analyst in &analysts {
        let bot = world
            .bots
            .bots
            .get(&analyst.id)
            .unwrap_or_else(|| panic!("analyst {} preserved", analyst.id));
        assert_eq!(bot.archetype, "analyst");
        assert!(bot.is_analyst);
        assert_eq!(bot.name, analyst.name);
        assert_eq!(bot.actor_id, format!("bot_analyst_{}", analyst.id));
        assert_eq!(bot.capital_tier, 1);
    }

    let pools = &content.agent_identities;
    let mut generated = 0_usize;
    for bot in world.bots.bots.values() {
        if !bot.id.starts_with("firm_") {
            continue;
        }
        generated += 1;
        assert!(
            bot.id.starts_with(&format!("firm_{}_", bot.archetype)),
            "generated id scheme: {}",
            bot.id
        );
        assert!(bot.id.is_ascii());
        assert!(!bot.slug.is_empty());
        assert!(bot.slug.is_ascii());
        assert!(bot.slug.chars().all(|ch| {
            ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_'
        }));
        assert!(!bot.name.trim().is_empty());
        assert!(bot.name.is_ascii());
        assert!(bot.name.chars().all(|ch| {
            ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '\'' | '&' | '.' | '-')
        }));
        assert!(!bot.initials.is_empty());
        assert!(bot.initials.len() <= 2 || bot.initials.is_ascii());
        assert!(
            bot.initials
                .chars()
                .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit())
        );
        assert!(bot.avatar_color.starts_with('#'));
        assert_eq!(bot.avatar_color.len(), 7);
        assert!(
            bot.avatar_color[1..]
                .chars()
                .all(|ch| ch.is_ascii_hexdigit())
        );
        assert!(!bot.tagline.trim().is_empty());
        assert!(!bot.bio.trim().is_empty());
        assert!(bot.tagline.is_ascii() && !bot.tagline.contains('<') && !bot.tagline.contains('>'));
        assert!(bot.bio.is_ascii() && !bot.bio.contains('<') && !bot.bio.contains('>'));
        assert!(!bot.tagline.contains('{') && !bot.bio.contains('{'));
        assert!(!domain::content::AgentIdentityConfig::contains_banned_token(&bot.name));
        assert!(!domain::content::AgentIdentityConfig::contains_banned_token(&bot.tagline));
        assert!(!domain::content::AgentIdentityConfig::contains_banned_token(&bot.bio));
        assert!(!bot.home_categories.is_empty());
        assert!(bot.home_categories.iter().all(|cat| !cat.trim().is_empty()));
        assert!(["balanced", "conservative", "aggressive"].contains(&bot.risk_profile.as_str()));
        assert!(!bot.strategy_traits.is_empty());
        assert!(bot.strategy_traits.len() <= 6);
        let unique_traits: BTreeSet<&String> = bot.strategy_traits.iter().collect();
        assert_eq!(unique_traits.len(), bot.strategy_traits.len());
        for trait_id in &bot.strategy_traits {
            assert!(
                pools.trait_vocabulary.contains(trait_id),
                "trait {trait_id} from T03 vocabulary"
            );
        }
        assert!(!bot.focus_skus.is_empty());
        assert!(bot.focus_skus.len() <= 6);
    }
    assert_eq!(generated, 966);
    assert_eq!(generated + founders.len() + analysts.len(), 1_000);

    let mut with_inventory = 0_usize;
    for bot in world.bots.bots.values() {
        let owned =
            world.owned_stacks(&bot.actor_id).len() + world.owned_instances(&bot.actor_id).len();
        if bot.archetype != "analyst" && owned > 0 {
            with_inventory += 1;
        }
        for stack in world.owned_stacks(&bot.actor_id) {
            assert_eq!(stack.owner_id, bot.actor_id);
        }
        for instance in world.owned_instances(&bot.actor_id) {
            assert_eq!(instance.owner_id, bot.actor_id);
        }
    }
    assert!(
        with_inventory >= 900,
        "generated non-analyst firms seed bounded inventory: {with_inventory}"
    );

    assert_supply_and_ledger(&mut world);
    assert!(
        !world
            .rules
            .simulation
            .population
            .bands
            .contains_key("liquidity_desk")
    );
    assert!(
        world
            .rules
            .simulation
            .population
            .bands
            .contains_key("market_maker")
    );

    // Idempotent: a second ensure does not add or duplicate agents.
    let before = world.bots.bots.len();
    world.ensure_bots_initialized(T0);
    assert_eq!(world.bots.bots.len(), before);
}

#[test]
fn founder_counting_overflow_and_include_founders_false_are_exact_and_documented() {
    let (world_included, _catalog, _content) =
        load_world_with(&common::curated_data_dir(), 730, small_uniform_bands(true));
    let expected_founders: BTreeMap<String, usize> = [
        ("market_maker", 4),
        ("flipper", 5),
        ("sniper", 3),
        ("collector_fund", 4),
        ("whale", 3),
        ("casual_cohort", 4),
        ("unboxer_alchemist", 5),
        ("analyst", 6),
    ]
    .into_iter()
    .map(|(archetype, count)| (archetype.to_string(), count))
    .collect();
    assert_eq!(world_included.active_agent_band_counts(), expected_founders);
    assert_eq!(world_included.bots.active_count(), 34);
    assert!(
        world_included
            .bots
            .bots
            .keys()
            .all(|id| !id.starts_with("firm_")),
        "founders exceeding band overflow without generating extras"
    );

    let (world_excluded, _catalog, _content) =
        load_world_with(&common::curated_data_dir(), 730, small_uniform_bands(false));
    let expected_with_generated: BTreeMap<String, usize> = expected_founders
        .iter()
        .map(|(archetype, count)| (archetype.clone(), count + 1))
        .collect();
    assert_eq!(
        world_excluded.active_agent_band_counts(),
        expected_with_generated
    );
    assert_eq!(world_excluded.bots.active_count(), 42);
    assert_eq!(
        world_excluded
            .bots
            .bots
            .keys()
            .filter(|id| id.starts_with("firm_"))
            .count(),
        8
    );
}

#[test]
fn population_is_deterministic_and_seed_sensitive() {
    let (world_a, _catalog, _content) = enabled_curated_world(731);
    let (world_b, _catalog, _content) = enabled_curated_world(731);
    assert_eq!(world_a.bots.bots, world_b.bots.bots);
    assert_eq!(
        world_a.active_agent_band_counts(),
        world_b.active_agent_band_counts()
    );
    assert_eq!(
        generated_identity_projection(&world_a),
        generated_identity_projection(&world_b)
    );

    let (world_c, _catalog, _content) = enabled_curated_world(732);
    assert_eq!(
        world_a.active_agent_band_counts(),
        world_c.active_agent_band_counts()
    );
    assert_ne!(
        generated_identity_projection(&world_a),
        generated_identity_projection(&world_c),
        "different world seeds change generated identities"
    );
    // Founders are content-defined and remain identical across seeds.
    for firm in &world_a.leagues.content.firms {
        let bot_a = world_a.bots.bots.get(&firm.id).expect("founder a");
        let bot_c = world_c.bots.bots.get(&firm.id).expect("founder c");
        assert_eq!(bot_a.name, bot_c.name);
        assert_eq!(bot_a.actor_id, bot_c.actor_id);
    }
}

#[test]
fn identity_generator_handles_collisions_deterministically_with_bounded_retry() {
    let (_catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let pools = &content.agent_identities;
    let empty_ids = BTreeSet::new();
    let empty_names = BTreeSet::new();
    let empty_slugs = BTreeSet::new();

    let first: GeneratedIdentity = generate_agent_identity(
        99,
        "flipper",
        7,
        pools,
        &empty_ids,
        &empty_names,
        &empty_slugs,
    );
    let repeat = generate_agent_identity(
        99,
        "flipper",
        7,
        pools,
        &empty_ids,
        &empty_names,
        &empty_slugs,
    );
    assert_eq!(
        first, repeat,
        "generator deterministic from seed/archetype/serial"
    );
    assert_eq!(first.id, "firm_flipper_7");

    let mut used_ids = BTreeSet::new();
    used_ids.insert(first.id.clone());
    let mut used_names = BTreeSet::new();
    used_names.insert(first.name.clone());
    let mut used_slugs = BTreeSet::new();
    used_slugs.insert(first.slug.clone());
    let second =
        generate_agent_identity(99, "flipper", 7, pools, &used_ids, &used_names, &used_slugs);
    let second_repeat =
        generate_agent_identity(99, "flipper", 7, pools, &used_ids, &used_names, &used_slugs);
    assert_eq!(second, second_repeat);
    assert_ne!(second.id, first.id);
    assert_ne!(
        second.name.to_ascii_lowercase(),
        first.name.to_ascii_lowercase()
    );
    assert_ne!(second.slug, first.slug);

    // Case-insensitive display-name collision set also forces a variant.
    let mut upper_names = BTreeSet::new();
    upper_names.insert(first.name.to_ascii_uppercase());
    let upper_collision = generate_agent_identity(
        99,
        "flipper",
        7,
        pools,
        &empty_ids,
        &upper_names,
        &empty_slugs,
    );
    assert_ne!(
        upper_collision.name.to_ascii_lowercase(),
        first.name.to_ascii_lowercase()
    );

    // Different seed changes identity generation.
    let other_seed = generate_agent_identity(
        100,
        "flipper",
        7,
        pools,
        &empty_ids,
        &empty_names,
        &empty_slugs,
    );
    assert_ne!(other_seed.name, first.name);
    assert_ne!(other_seed.bio, first.bio);

    // Bounded retries over a long run never duplicate ids/names/slugs.
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut slugs = BTreeSet::new();
    for serial in 1..=200_u64 {
        let identity =
            generate_agent_identity(4242, "casual_cohort", serial, pools, &ids, &names, &slugs);
        assert!(ids.insert(identity.id.clone()));
        assert!(names.insert(identity.name.to_ascii_lowercase()));
        assert!(slugs.insert(identity.slug.clone()));
        assert!(!identity.tagline.is_empty());
        assert!(!identity.bio.is_empty());
        assert!(!identity.home_categories.is_empty());
        assert!(!identity.strategy_traits.is_empty());
    }
    assert_eq!(ids.len(), 200);
    assert_eq!(names.len(), 200);
    assert_eq!(slugs.len(), 200);
}

#[test]
fn stress_2000_population_builds_deterministically_within_timeout() {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let default_population = content.config.simulation.population.clone();
    assert_eq!(default_population.stress_multiplier_bps, 20_000);
    let stress_targets = population_targets(&default_population, true);
    let expected_stress: BTreeMap<String, usize> = canonical_bands()
        .into_iter()
        .map(|(archetype, count)| (archetype, count * 2))
        .collect();
    assert_eq!(stress_targets, expected_stress);
    assert_eq!(stress_targets.values().sum::<usize>(), 2_000);

    let build_stress = || {
        let config = content.config.clone();
        let mut world = engine::world::initialize_new_world(&catalog, &content, &config, 730, T0)
            .expect("base world");
        assert!(!world.bots.initialized);
        world.rules.simulation.population.enabled = true;
        let started = Instant::now();
        assert!(world.initialize_agent_population(T0, true));
        let elapsed = started.elapsed();
        (world, elapsed)
    };

    let (mut world_a, elapsed_a) = build_stress();
    assert!(
        elapsed_a < STRESS_TIMEOUT,
        "stress population build took {elapsed_a:?} (limit {STRESS_TIMEOUT:?})"
    );
    let stress_snapshot_bytes =
        serde_json::to_vec(&world_a.to_snapshot_value().expect("stress snapshot"))
            .expect("json")
            .len();
    eprintln!(
        "stress 2,000 population build: {elapsed_a:?}, snapshot bytes: {stress_snapshot_bytes}"
    );
    assert_eq!(world_a.active_agent_band_counts(), expected_stress);
    assert_unique_population(&world_a, 2_000);
    assert_supply_and_ledger(&mut world_a);

    let (world_b, _elapsed_b) = build_stress();
    assert_eq!(world_a.bots.bots, world_b.bots.bots);
    assert_eq!(
        generated_identity_projection(&world_a),
        generated_identity_projection(&world_b)
    );
}

#[test]
fn release_default_enables_1000_population_and_legacy_disabled_path_preserves_small_static_counts()
{
    let (repository_catalog, repository_content) =
        common::load_catalog_and_content(&common::repository_data_dir());
    let _ = repository_catalog;
    let population = &repository_content.config.simulation.population;
    assert!(
        population.enabled,
        "committed release config enables the generated 1,000-agent population by default"
    );
    assert_eq!(
        population.bands,
        domain::content::config::default_population_bands()
    );
    assert_eq!(
        population
            .bands
            .values()
            .map(|c| u64::from(*c))
            .sum::<u64>(),
        1_000
    );
    assert_eq!(population.stress_multiplier_bps, 20_000);
    assert_eq!(population.max_active, 2_000);
    assert_eq!(population.max_archived, 4_000);
    assert!(population.include_founders);

    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let config = content.config.clone();
    assert!(!config.simulation.population.enabled);
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    assert!(
        !world.bots.initialized,
        "legacy disabled config does not seed bots during world init"
    );
    world.ensure_bots_initialized(T0);
    assert!(world.bots.initialized);
    assert_eq!(world.bots.active_count(), 34);
    assert_eq!(
        world.active_agent_band_counts(),
        [
            ("market_maker", 4),
            ("flipper", 5),
            ("sniper", 3),
            ("collector_fund", 4),
            ("whale", 3),
            ("casual_cohort", 4),
            ("unboxer_alchemist", 5),
            ("analyst", 6),
        ]
        .into_iter()
        .map(|(archetype, count)| (archetype.to_string(), count))
        .collect()
    );
    assert!(
        world.bots.bots.keys().all(|id| !id.starts_with("firm_")),
        "disabled legacy path uses static counts only"
    );
    world.validate_supply_ledger().expect("legacy ledger valid");
    assert_eq!(money_supply(&world).conservation_residual_cents, 0);
}

#[test]
fn population_snapshot_and_hydration_preserve_identities_accounts_and_ledger() {
    let (world, catalog, content) = enabled_curated_world(733);
    let before_bots = world.bots.bots.clone();
    let before_counts = world.active_agent_band_counts();
    let before_ledger = world.supply_ledger.clone();
    let before_balances: BTreeMap<String, (i64, i64)> = before_bots
        .values()
        .map(|bot| {
            (
                bot.actor_id.clone(),
                world.bot_balances_cents(&bot.actor_id),
            )
        })
        .collect();
    let value = world.to_snapshot_value().expect("snapshot");
    let snapshot_bytes = serde_json::to_vec(&value).expect("json").len();
    // Measured baseline: legacy 34-bot curated snapshot is ~12.5 MB; the
    // enabled 1,000-agent population adds ~3.0 MB (measured ~15.5 MB total).
    eprintln!("enabled 1,000 population snapshot bytes: {snapshot_bytes}");
    assert!(
        snapshot_bytes > 0 && snapshot_bytes < 25_000_000,
        "snapshot budget guard: {snapshot_bytes} bytes"
    );

    let mut decoded = World::from_snapshot_value(value).expect("decode");
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    assert_eq!(decoded.bots.bots.len(), before_bots.len());
    assert_eq!(decoded.bots.bots, before_bots);
    assert_eq!(decoded.active_agent_band_counts(), before_counts);
    assert_eq!(decoded.agent_accounts().len(), before_bots.len());
    assert_eq!(decoded.supply_ledger, before_ledger);
    for bot in before_bots.values() {
        assert_eq!(
            decoded.bot_balances_cents(&bot.actor_id),
            before_balances[&bot.actor_id]
        );
        assert_eq!(decoded.firm_actor_id(&bot.id), Some(bot.actor_id.clone()));
    }
    decoded
        .validate_supply_ledger()
        .expect("hydrated ledger valid");
    assert_eq!(money_supply(&decoded).conservation_residual_cents, 0);
    assert_eq!(
        money_supply(&decoded).total_cents,
        money_supply(&world).total_cents
    );
}

#[test]
fn population_targets_validate_canonical_bands_stress_and_limits() {
    let default = SimulationConfig::default();
    let base = population_targets(&default.population, false);
    assert_eq!(base, canonical_bands());
    assert_eq!(base.values().sum::<usize>(), 1_000);
    let stress = population_targets(&default.population, true);
    assert_eq!(
        stress,
        canonical_bands()
            .into_iter()
            .map(|(archetype, count)| (archetype, count * 2))
            .collect()
    );
    assert_eq!(stress.values().sum::<usize>(), 2_000);

    // Fractional stress scaling distributes the exact integer total.
    let mut fractional = default.population.clone();
    fractional.bands = [
        "market_maker",
        "flipper",
        "sniper",
        "collector_fund",
        "whale",
        "casual_cohort",
        "unboxer_alchemist",
        "analyst",
    ]
    .into_iter()
    .map(|archetype| (archetype.to_string(), 1))
    .collect();
    fractional.stress_multiplier_bps = 12_500;
    assert!(
        SimulationConfig {
            population: fractional.clone(),
            ..SimulationConfig::default()
        }
        .validate()
        .is_ok()
    );
    let scaled = population_targets(&fractional, true);
    assert_eq!(scaled.len(), 8);
    assert_eq!(scaled.values().sum::<usize>(), 10);
    assert_eq!(scaled, population_targets(&fractional, true));

    let invalid_unknown = SimulationConfig {
        population: {
            let mut pop = default.population.clone();
            pop.enabled = true;
            pop.bands.insert("liquidity_desk".to_string(), 10);
            pop
        },
        ..SimulationConfig::default()
    };
    assert!(invalid_unknown.validate().is_err());
    assert!(try_population_targets(&invalid_unknown.population, false).is_err());

    let invalid_missing = SimulationConfig {
        population: {
            let mut pop = default.population.clone();
            pop.enabled = true;
            pop.bands.remove("analyst");
            pop
        },
        ..SimulationConfig::default()
    };
    assert!(invalid_missing.validate().is_err());
    assert!(try_population_targets(&invalid_missing.population, false).is_err());

    let invalid_max_active = SimulationConfig {
        population: {
            let mut pop = default.population.clone();
            pop.enabled = true;
            pop.bands.insert("market_maker".to_string(), 2_001);
            pop
        },
        ..SimulationConfig::default()
    };
    assert!(invalid_max_active.validate().is_err());
    assert!(try_population_targets(&invalid_max_active.population, false).is_err());

    let invalid_stress_bound = SimulationConfig {
        population: {
            let mut pop = default.population.clone();
            pop.enabled = true;
            pop.max_active = 1_500;
            pop
        },
        ..SimulationConfig::default()
    };
    assert!(invalid_stress_bound.validate().is_err());
    assert!(try_population_targets(&invalid_stress_bound.population, true).is_err());

    let invalid_empty = SimulationConfig {
        population: {
            let mut pop = default.population.clone();
            pop.enabled = true;
            pop.bands.clear();
            pop
        },
        ..SimulationConfig::default()
    };

    assert!(invalid_empty.validate().is_err());
}

#[test]
fn default_partner_page_keeps_house_contacts_and_legacy_bots_visible_with_1000_agents() {
    let (world, _catalog, _content) = enabled_curated_world(730);
    let page = engine::exchange::list_partners_page(&world, None, None, None, None);
    assert!(
        page.total > 100,
        "generated roster should exceed one default page"
    );
    let ids: Vec<&str> = page
        .items
        .iter()
        .map(|info| info.partner.id.as_str())
        .collect();
    for expected in ["trade_desk", "contact_mara_voss", "bot_collector"] {
        assert!(
            ids.contains(&expected),
            "default partner page must keep {expected} visible, got {ids:?}"
        );
    }
    assert_eq!(page.items.len(), 100);
    let next =
        engine::exchange::list_partners_page(&world, None, None, None, page.next_cursor.as_deref());
    assert!(
        !next.items.is_empty(),
        "cursor returns the next partner page"
    );
    assert!(
        next.items
            .iter()
            .all(|info| !ids.iter().any(|id| *id == info.partner.id)),
        "cursor page must not repeat first-page partners"
    );
}
