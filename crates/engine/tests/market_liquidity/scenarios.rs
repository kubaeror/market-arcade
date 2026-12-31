//! Warm-up prints, ladder parity/atomicity and desk lifecycle coverage.

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::{Difficulty, Venue, Wallet};
use engine::WorldError;
use engine::economy::money_supply;
use engine::world::World;

use super::support::{
    enabled_world, enabled_world_with, funded_profile, market_order, stackable_ask_sku,
    tradable_skus,
};

fn warm_up_world_counts(world: &World) -> (usize, u64, usize, usize, i64, i64) {
    let daybreak = world
        .firm_actor_id("daybreak_flips")
        .expect("daybreak actor");
    let tide = world.firm_actor_id("tide_market").expect("tide actor");
    let prints: Vec<_> = world
        .tape
        .entries
        .iter()
        .filter(|entry| entry.venue == Venue::Market)
        .collect();
    let qty: u64 = prints.iter().map(|entry| entry.qty).sum();
    let daybreak_prints = prints
        .iter()
        .filter(|entry| entry.buyer_id == daybreak || entry.seller_id == daybreak)
        .count();
    let tide_prints = prints
        .iter()
        .filter(|entry| entry.buyer_id == tide || entry.seller_id == tide)
        .count();
    let daybreak_volume: i64 = prints
        .iter()
        .filter(|entry| entry.buyer_id == daybreak || entry.seller_id == daybreak)
        .map(|entry| entry.gross_cents)
        .sum();
    let tide_volume: i64 = prints
        .iter()
        .filter(|entry| entry.buyer_id == tide || entry.seller_id == tide)
        .map(|entry| entry.gross_cents)
        .sum();
    (
        prints.len(),
        qty,
        daybreak_prints,
        tide_prints,
        daybreak_volume,
        tide_volume,
    )
}

#[test]
fn warm_up_generates_real_market_prints_for_daybreak_and_tide_and_desks() {
    let (mut world, _) = enabled_world(730);
    let daybreak_actor = world
        .firm_actor_id("daybreak_flips")
        .expect("daybreak flips present");
    let tide_actor = world
        .firm_actor_id("tide_market")
        .expect("tide market present");
    world.advance_ticks(144);
    let market_prints: Vec<_> = world
        .tape
        .entries
        .iter()
        .filter(|entry| entry.venue == Venue::Market)
        .collect();
    let total_qty: u64 = market_prints.iter().map(|entry| entry.qty).sum();
    assert!(
        !market_prints.is_empty(),
        "warm-up must produce Market prints"
    );
    assert!(total_qty > 0);
    for entry in &market_prints {
        assert_ne!(entry.buyer_id, entry.seller_id, "no fake/self prints");
        assert!(
            world.profile(&entry.buyer_id).is_some()
                || world
                    .bots
                    .bots
                    .values()
                    .any(|bot| bot.actor_id == entry.buyer_id)
                || world.venue_accounts.accounts.contains_key(&entry.buyer_id)
        );
        assert!(
            world.profile(&entry.seller_id).is_some()
                || world
                    .bots
                    .bots
                    .values()
                    .any(|bot| bot.actor_id == entry.seller_id)
                || world.venue_accounts.accounts.contains_key(&entry.seller_id)
        );
    }
    let daybreak_skus: BTreeSet<String> = market_prints
        .iter()
        .filter(|entry| entry.buyer_id == daybreak_actor || entry.seller_id == daybreak_actor)
        .map(|entry| entry.sku.clone())
        .collect();
    let tide_skus: BTreeSet<String> = market_prints
        .iter()
        .filter(|entry| entry.buyer_id == tide_actor || entry.seller_id == tide_actor)
        .map(|entry| entry.sku.clone())
        .collect();
    assert!(!daybreak_skus.is_empty(), "daybreak must trade on Market");
    assert!(!tide_skus.is_empty(), "tide must trade on Market");
    let shared_skus: Vec<String> = daybreak_skus.intersection(&tide_skus).cloned().collect();
    assert!(
        !shared_skus.is_empty(),
        "Daybreak and Tide must trade a shared SKU through real fills"
    );
    let warm_counts = warm_up_world_counts(&world);
    let warm_print_count = market_prints.len();
    let warm_qty = total_qty;
    for actor in [&daybreak_actor, &tide_actor] {
        let actor_prints = market_prints
            .iter()
            .filter(|entry| entry.buyer_id == *actor || entry.seller_id == *actor)
            .count();
        assert!(
            actor_prints > 0,
            "firm actor {actor} must have >=1 Market print, got {actor_prints}"
        );
    }
    drop(market_prints);
    for firm_id in ["daybreak_flips", "tide_market"] {
        let profile = world
            .agent_public_profile_view(firm_id, world.world_time_ms)
            .expect("public profile");
        assert!(profile.public_stats.prints > 0, "{firm_id} prints");
        assert!(profile.public_stats.volume_cents > 0, "{firm_id} volume");
        let observation = world
            .leagues
            .rival_capital
            .get(firm_id)
            .expect("rival capital ledger observation");
        assert!(
            observation.net_worth_cents > 0 && observation.cash_cents >= 0,
            "{firm_id} rival capital stats"
        );
    }
    // A real player profile print on the same shared SKU populates the
    // shared-SKU rivalry ledger and score for both Daybreak and Tide.
    let trader = world
        .create_profile(
            "T35 Warmup Trader",
            Difficulty::Standard,
            None,
            world.world_time_ms,
        )
        .expect("profile")
        .id;
    let shared_sku = shared_skus
        .iter()
        .min_by_key(|sku| {
            world
                .liquidity_book(sku)
                .ok()
                .and_then(|book| book.asks.first().map(|level| level.price_cents))
                .unwrap_or(i64::MAX)
        })
        .cloned()
        .expect("shared SKU");
    let share_ask = world.liquidity_book(&shared_sku).expect("book").asks[0].clone();
    let trader_cash = world.venue_balance(&trader, Wallet::Market);
    assert!(
        trader_cash >= share_ask.price_cents,
        "starting trader cash covers shared SKU ask"
    );
    let mut share_request = market_order("buy", &shared_sku, 1, share_ask.price_cents);
    share_request.quote_id = Some(share_ask.quote_id.clone());
    world
        .place_order(&trader, &share_request, world.world_time_ms)
        .expect("real shared-SKU profile print");
    for (firm_id, rival_actor) in [
        ("daybreak_flips", &daybreak_actor),
        ("tide_market", &tide_actor),
    ] {
        let ledger = world.compute_rivalry_ledger(&trader, firm_id);
        assert!(
            ledger.shared_skus.contains(&shared_sku),
            "{firm_id} shared SKU ledger includes {shared_sku}"
        );
        assert!(ledger.profile_volume_cents > 0, "{firm_id} profile volume");
        assert!(ledger.rival_volume_cents > 0, "{firm_id} rival volume");
        assert!(
            ledger.rivalry_score != 0 || ledger.rivalry_label != "Even",
            "{firm_id} rivalry score/label populated: {:?}",
            ledger.rivalry_score
        );
        let profile_view = world
            .rival_profile_view(firm_id, world.world_time_ms)
            .expect("rival profile view");
        assert!(
            profile_view.firm.public_prints > 0,
            "{firm_id} rival profile prints"
        );
        let fin = world
            .agent_financials(rival_actor)
            .expect("rival financials");
        assert!(fin.net_worth_cents > 0);
    }
    let (
        repeat_print_count,
        repeat_qty,
        repeat_daybreak,
        repeat_tide,
        repeat_daybreak_volume,
        repeat_tide_volume,
    ) = {
        let (mut repeat, _) = enabled_world(730);
        repeat.advance_ticks(144);
        warm_up_world_counts(&repeat)
    };
    assert_eq!(
        warm_print_count, repeat_print_count,
        "deterministic print count"
    );
    assert_eq!(warm_qty, repeat_qty, "deterministic print volume");
    assert_eq!(warm_counts.2, repeat_daybreak);
    assert_eq!(warm_counts.3, repeat_tide);
    assert_eq!(warm_counts.4, repeat_daybreak_volume);
    assert_eq!(warm_counts.5, repeat_tide_volume);
    world.advance_ticks(1);
    // Static runtime support (see activity checks below) must not leave
    // negative balances or fake ledger drift.
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        assert!(world.venue_balance(&bot.actor_id, Wallet::Market) >= 0);
        assert!(world.venue_balance(&bot.actor_id, Wallet::Vault) >= 0);
    }
    world
        .validate_supply_ledger()
        .expect("ledger valid after warm-up");
    let supply = money_supply(&world);
    assert_eq!(supply.conservation_residual_cents, 0);
    eprintln!(
        "T35 warm-up: {warm_print_count} Market prints, {warm_qty} qty, daybreak/tide prints ok"
    );
}

#[test]
fn preview_and_execution_match_on_frozen_multi_level_multi_desk_ladder() {
    let (mut world, _, _) = enabled_world_with(740, |config| {
        config.simulation.liquidity.max_quote_units = 2;
        config.simulation.liquidity.levels_per_side = 2;
    });
    let buyer = funded_profile(&mut world, "T35 Frozen Ladder Buyer");
    let sku = stackable_ask_sku(&world);
    let book_before = world.liquidity_book(&sku).expect("book");
    let total_ask_units: u64 = book_before.asks.iter().map(|level| level.qty).sum();
    assert!(total_ask_units >= 4);
    let qty = i64::try_from(total_ask_units.saturating_sub(1).min(8)).unwrap_or(3);
    assert!(qty >= 3);
    let max_price = book_before
        .asks
        .iter()
        .map(|level| level.price_cents)
        .max()
        .expect("ask")
        + 10;
    let request = market_order("buy", &sku, qty, max_price);
    let preview = world.preview_order(&buyer, &request).expect("preview");
    assert_eq!(preview.immediate_fill_qty, u64::try_from(qty).unwrap_or(0));
    let preview_levels: BTreeMap<i64, u64> = preview
        .levels
        .iter()
        .map(|level| (level.price_cents, level.qty))
        .collect();
    assert!(preview_levels.len() >= 2, "preview spans multiple levels");
    let outcome = world
        .place_order(&buyer, &request, world.world_time_ms)
        .expect("execution");
    let mut actual_levels: BTreeMap<i64, u64> = BTreeMap::new();
    let mut sellers = BTreeSet::new();
    let mut makers = BTreeSet::new();
    let mut actual_gross = 0_i64;
    let mut actual_qty = 0_u64;
    for trade in &outcome.trades {
        *actual_levels.entry(trade.unit_price_cents).or_insert(0) += trade.qty;
        actual_gross = actual_gross.saturating_add(trade.gross_cents);
        actual_qty = actual_qty.saturating_add(trade.qty);
        sellers.insert(trade.seller_id.clone());
        if let Some(maker) = &trade.maker_order_id {
            makers.insert(maker.clone());
        }
    }
    assert_eq!(actual_qty, preview.immediate_fill_qty);
    assert_eq!(actual_gross, preview.immediate_gross_cents);
    assert_eq!(
        actual_levels, preview_levels,
        "preview/execution level parity"
    );
    assert!(
        sellers.len() >= 2,
        "fills span multiple independent desk owners"
    );
    assert!(makers.len() >= 2, "fills span multiple quote ids");
    assert!(!world.liquidity.mandates.is_empty());
    assert!(
        world
            .liquidity
            .mandates
            .values()
            .any(|mandate| mandate.inventory_delta_units != 0)
    );
    let book_after = world.liquidity_book(&sku).expect("book after");
    assert_ne!(
        book_after, book_before,
        "fills update mandate skew/generation after batch"
    );
    assert!(!book_after.bids.is_empty() && !book_after.asks.is_empty());
    assert!(
        book_after.bids[0].price_cents < book_after.asks[0].price_cents,
        "global best bid must stay below best ask"
    );
    // A fresh preview after the batch sees the updated frozen book and still
    // matches execution exactly.
    let next_request = market_order(
        "buy",
        &sku,
        1,
        book_after.asks.last().unwrap().price_cents + 10,
    );
    let next_preview = world
        .preview_order(&buyer, &next_request)
        .expect("next preview");
    let next_outcome = world
        .place_order(&buyer, &next_request, world.world_time_ms)
        .expect("next execution");
    let next_gross: i64 = next_outcome
        .trades
        .iter()
        .map(|trade| trade.gross_cents)
        .sum();
    assert_eq!(next_gross, next_preview.immediate_gross_cents);
}

#[test]
fn low_cash_and_failed_multi_level_derived_fills_are_atomic_and_ledger_green() {
    let (mut world, _, _) = enabled_world_with(741, |config| {
        config.simulation.liquidity.max_quote_units = 2;
        config.simulation.liquidity.levels_per_side = 2;
    });
    let buyer = funded_profile(&mut world, "T35 Atomic Buyer");
    let sku = stackable_ask_sku(&world);
    let book = world.liquidity_book(&sku).expect("book");
    let total_ask_units: u64 = book.asks.iter().map(|level| level.qty).sum();
    let qty = i64::try_from(total_ask_units.min(8)).unwrap_or(4);
    let max_price = book.asks.iter().map(|l| l.price_cents).max().unwrap() + 10;
    let request = market_order("buy", &sku, qty, max_price);
    let preview = world.preview_order(&buyer, &request).expect("preview");
    assert!(preview.immediate_gross_cents > 0);
    // Exact-preview cash succeeds atomically and spends exactly the preview gross.
    world
        .profile_mut(&buyer)
        .expect("profile")
        .balances
        .market_cents = preview.immediate_gross_cents;
    let cash_before = world.venue_balance(&buyer, Wallet::Market);
    let live_before = world.supply_ledger_summary().live_units;
    let tape_before = world.tape.entries.len();
    let outcome = world
        .place_order(&buyer, &request, world.world_time_ms)
        .expect("exact preview cash fill succeeds atomically");
    let spent: i64 = outcome.trades.iter().map(|trade| trade.gross_cents).sum();
    assert_eq!(spent, preview.immediate_gross_cents);
    assert_eq!(world.venue_balance(&buyer, Wallet::Market), 0);
    assert_eq!(cash_before, preview.immediate_gross_cents);
    assert_eq!(world.tape.entries.len(), tape_before + outcome.trades.len());
    assert!(world.supply_ledger_summary().live_units >= live_before);
    world
        .validate_supply_ledger()
        .expect("ledger valid after atomic fill");
    // One cent short fails before any mutation and leaves the entire world
    // value (accounts, inventory, ledger, mandates, orders, tape, stats) equal.
    let (mut blocked, _, _) = enabled_world_with(742, |config| {
        config.simulation.liquidity.max_quote_units = 2;
        config.simulation.liquidity.levels_per_side = 2;
    });
    let blocked_buyer = funded_profile(&mut blocked, "T35 Blocked Buyer");
    let blocked_sku = stackable_ask_sku(&blocked);
    let blocked_book = blocked.liquidity_book(&blocked_sku).expect("book");
    let blocked_qty = i64::try_from(
        blocked_book
            .asks
            .iter()
            .map(|level| level.qty)
            .sum::<u64>()
            .min(8),
    )
    .unwrap_or(4);
    let blocked_max = blocked_book
        .asks
        .iter()
        .map(|l| l.price_cents)
        .max()
        .unwrap()
        + 10;
    let blocked_request = market_order("buy", &blocked_sku, blocked_qty, blocked_max);
    let blocked_preview = blocked
        .preview_order(&blocked_buyer, &blocked_request)
        .expect("preview");
    blocked
        .profile_mut(&blocked_buyer)
        .expect("profile")
        .balances
        .market_cents = blocked_preview.immediate_gross_cents - 1;
    let before = serde_json::to_value(&blocked).expect("world before");
    let ledger_before = blocked.supply_ledger.clone();
    let mandates_before = blocked.liquidity.mandates.clone();
    let orders_before = blocked.market.orders.len();
    let tape_before = blocked.tape.entries.len();
    let err = blocked
        .place_order(&blocked_buyer, &blocked_request, blocked.world_time_ms)
        .expect_err("one cent short must fail");
    assert!(matches!(err, WorldError::InsufficientFunds { .. }));
    assert_eq!(
        serde_json::to_value(&blocked).expect("world after"),
        before,
        "failed derived fill must leave zero mutation"
    );
    assert_eq!(blocked.supply_ledger, ledger_before);
    assert_eq!(blocked.liquidity.mandates, mandates_before);
    assert_eq!(blocked.market.orders.len(), orders_before);
    assert_eq!(blocked.tape.entries.len(), tape_before);
    blocked
        .validate_supply_ledger()
        .expect("ledger valid after failure");
}

fn assert_minimum_desk_coverage(world: &World, skus: &[String], min_desks: usize) {
    let active_mm: BTreeSet<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "market_maker")
        .map(|bot| bot.actor_id.clone())
        .collect();
    for sku in skus {
        let book = world
            .liquidity_book(sku)
            .unwrap_or_else(|err| panic!("book for {sku}: {err}"));
        assert!(book.executable, "{sku} lacks executable liquidity");
        let bid_owners: BTreeSet<&str> = book.bids.iter().map(|l| l.owner_id.as_str()).collect();
        let ask_owners: BTreeSet<&str> = book.asks.iter().map(|l| l.owner_id.as_str()).collect();
        assert!(
            bid_owners.len() >= min_desks,
            "{sku} bid owners {bid_owners:?} below {min_desks}"
        );
        assert!(
            ask_owners.len() >= min_desks,
            "{sku} ask owners {ask_owners:?} below {min_desks}"
        );
        assert!(bid_owners.iter().all(|owner| active_mm.contains(*owner)));
        assert!(ask_owners.iter().all(|owner| active_mm.contains(*owner)));
    }
}

#[test]
fn lifecycle_retire_birth_replenish_bankrupt_split_reassign_desks_and_keep_two_owners() {
    let (mut world, _) = enabled_world(744);
    let min_desks = usize::from(world.rules.simulation.liquidity.min_desks_per_sku);
    let all = tradable_skus(&world);
    let sample: Vec<String> = all
        .iter()
        .enumerate()
        .filter(|(index, _)| index % (all.len() / 128).max(1) == 0)
        .map(|(_, sku)| sku.clone())
        .collect();
    let sku = stackable_ask_sku(&world);
    let buyer = funded_profile(&mut world, "T35 Lifecycle Buyer");
    let ask = world.liquidity_book(&sku).expect("book").asks[0].clone();
    let mut fill_request = market_order("buy", &sku, 1, ask.price_cents);
    fill_request.quote_id = Some(ask.quote_id.clone());
    world
        .place_order(&buyer, &fill_request, world.world_time_ms)
        .expect("seed mandate");
    assert!(
        world
            .liquidity
            .mandates
            .values()
            .any(|mandate| mandate.desk_actor == ask.owner_id)
    );
    let retired_firm = world
        .firm_id_for_actor_alias(&ask.owner_id)
        .expect("desk firm id");
    assert!(world.retire_agent(&retired_firm, world.world_time_ms + 1));
    assert!(
        !world
            .liquidity
            .desks
            .iter()
            .any(|desk| desk.actor_id == ask.owner_id),
        "retired desk removed from roster"
    );
    assert!(
        !world
            .liquidity
            .mandates
            .values()
            .any(|mandate| mandate.desk_actor == ask.owner_id),
        "stale mandate removed for retired desk"
    );
    for mandate in world.liquidity.mandates.values() {
        assert!(
            world
                .liquidity
                .desks
                .iter()
                .any(|desk| desk.actor_id == mandate.desk_actor),
            "mandate references an inactive/removed desk"
        );
    }
    assert_minimum_desk_coverage(&world, &sample, min_desks);
    // Birth of a new market maker adds a real desk and preserves coverage.
    let born = world
        .birth_agent("market_maker", world.world_time_ms + 2)
        .expect("market maker birth");
    let born_actor = world.firm_actor_id(&born).expect("born market maker actor");
    assert!(
        world
            .liquidity
            .desks
            .iter()
            .any(|desk| desk.actor_id == born_actor)
    );
    assert_minimum_desk_coverage(&world, &sample, min_desks);
    // Replenish path (birth_agent_with_pool) also rebuilds the roster.
    let generated_mm = world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && bot.archetype == "market_maker"
                && bot.id.starts_with("firm_")
                && bot.actor_id != born_actor
        })
        .map(|bot| bot.id.clone())
        .expect("generated market maker");
    assert!(world.retire_agent(&generated_mm, world.world_time_ms + 3));
    let delay = world.rules.simulation.population.replenish_delay_ticks;
    let tick_ms = u64::try_from(world.rules.tick_ms.max(1)).unwrap_or(300_000);
    let due_now = world.world_time_ms.saturating_add(
        i64::try_from(delay.saturating_add(2).saturating_mul(tick_ms)).unwrap_or(0),
    );
    let replenished = world.replenish_population(due_now);
    assert!(replenished >= 1, "replenishment births a replacement desk");
    assert_minimum_desk_coverage(&world, &sample, min_desks);
    // Bankrupt path also reassigns/rebuilds without stale owners or mandates.
    let bankrupt_firm = world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && bot.archetype == "market_maker"
                && bot.id.starts_with("firm_")
                && bot.id != generated_mm
        })
        .map(|bot| bot.id.clone())
        .expect("second generated market maker");
    let bankrupt_actor = world.firm_actor_id(&bankrupt_firm).expect("actor");
    assert!(world.bankrupt_agent(&bankrupt_firm, world.world_time_ms + 4));
    assert!(
        !world
            .liquidity
            .desks
            .iter()
            .any(|desk| desk.actor_id == bankrupt_actor)
    );
    assert_minimum_desk_coverage(&world, &sample, min_desks);
    // Split-off of a market-maker parent creates a new real desk account.
    let parent_firm = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "market_maker")
        .map(|bot| bot.id.clone())
        .expect("parent market maker");
    let child = world
        .split_off_agent(&parent_firm, world.world_time_ms + 5)
        .expect("split-off child");
    let child_actor = world.firm_actor_id(&child).expect("child actor");
    assert!(
        world
            .liquidity
            .desks
            .iter()
            .any(|desk| desk.actor_id == child_actor)
    );
    assert_minimum_desk_coverage(&world, &all, min_desks);
}
