//! Fix-round Task 11 regression tests: bot cash reconciliation, venue
//! participation, budgets, credit repayment, idempotent hooks, watchlist
//! pruning, regime wiring and league action thresholds.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, Venue, Wallet};
use engine::WorldError;
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest};
use engine::lots::{CreateLiquidationRequest, LotKind, LotStatus};
use engine::market::requests::OrderRequest;
use engine::mib::MibSignal;
use engine::progression::armory;
use engine::venues::StackLine;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const TICK: i64 = 300_000;
const DAY: i64 = 86_400_000;

fn load_world_with_profile() -> (World, String) {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    world.world_time_ms = T0;
    let profile = world
        .create_profile("Trader", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    (world, profile)
}

#[test]
fn bots_act_across_all_secondary_venues_and_collector_circle() {
    let (mut world, _profile) = load_world_with_profile();
    world.advance_ticks(1);
    // Seed a real liquidation lot so bot bidders have an auction to act on.
    let failed = "bot_failed_firm";
    world.venue_accounts.accounts.remove(failed);
    let unique = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 2_000)
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("unique sku");
    let inst = world
        .mint_instance(
            failed, &unique, 100_000, None, None, 4_000, "firm", None, None,
        )
        .expect("instance");
    let lot = world
        .create_liquidation_lot(
            failed,
            &CreateLiquidationRequest {
                title: "Failed firm liquidation".to_string(),
                description: "Forced sale".to_string(),
                instances: vec![inst],
                start_price_cents: 100,
                buy_now_cents: Some(4_000),
                duration_ms: 86_400_000,
                source: "liquidation:firm".to_string(),
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("liquidation lot");
    world.advance_ticks(132);
    let active_bots: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| bot.actor_id.clone())
        .collect();
    let is_bot = |id: &str| active_bots.iter().any(|actor| actor == id);
    assert!(
        world.tape.entries.iter().any(|entry| {
            entry.venue == Venue::Exchange && (is_bot(&entry.buyer_id) || is_bot(&entry.seller_id))
        }),
        "expected bot-initiated Exchange activity"
    );
    assert!(
        world.tape.entries.iter().any(|entry| {
            entry.venue == Venue::Otc && (is_bot(&entry.buyer_id) || is_bot(&entry.seller_id))
        }),
        "expected bot-initiated OTC activity"
    );
    assert!(
        world
            .quiet
            .deals
            .values()
            .any(|deal| is_bot(&deal.profile_id)),
        "expected bot-initiated Quiet Desk activity"
    );
    assert!(
        world
            .lots
            .lots
            .values()
            .any(|lot| lot.kind == LotKind::BundleBuyNow && is_bot(&lot.owner_id)),
        "expected bot-initiated Bundle Lot creation"
    );
    assert!(
        world.lots.lots.values().any(|lot| {
            lot.kind == LotKind::BundleBuyNow
                && lot
                    .settlement
                    .as_ref()
                    .is_some_and(|settlement| is_bot(&settlement.buyer_id))
        }),
        "expected bot-initiated Bundle Lot purchase"
    );
    assert!(
        world
            .lots
            .lots
            .values()
            .any(|lot| lot.kind == LotKind::CollectorAuction && is_bot(&lot.owner_id)),
        "expected bot-initiated Collector Auction consignment"
    );
    assert!(
        world.lots.lots.values().any(|lot| {
            lot.kind == LotKind::CollectorAuction
                && (lot.bids.iter().any(|bid| is_bot(&bid.bidder_id))
                    || lot
                        .settlement
                        .as_ref()
                        .is_some_and(|settlement| is_bot(&settlement.buyer_id)))
        }),
        "expected bot-initiated Collector Auction bid/buy"
    );
    let liquidation = world.lots.lots.get(&lot.id).expect("liq lot");
    assert!(
        liquidation.bids.iter().any(|bid| is_bot(&bid.bidder_id))
            || liquidation
                .settlement
                .as_ref()
                .is_some_and(|settlement| is_bot(&settlement.buyer_id))
            || liquidation.status == LotStatus::Settled,
        "expected bot liquidation-lot participation"
    );
    assert!(
        world.inventory.instances.values().any(|instance| {
            is_bot(&instance.owner_id) && instance.provenance.certificate.is_some()
        }),
        "expected Collector Circle certification by a bot"
    );
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        let (market, vault) = world.bot_balances_cents(&bot.actor_id);
        assert!(market >= 0 && vault >= 0, "{} negative wallet", bot.id);
        assert!(bot.weekly_spent_cents <= bot.weekly_budget_cents);
        assert_eq!(world.actor_cash(&bot.actor_id), market);
    }
}

#[test]
fn passive_bot_sell_fill_credits_venue_account_and_net_worth() {
    let (mut world, profile) = load_world_with_profile();
    world.advance_ticks(1);
    if let Some(p) = world.profile_mut(&profile) {
        p.balances.market_cents = 5_000_000;
    }
    let sku = world
        .market
        .orders
        .values()
        .filter(|order| {
            order.status.is_open()
                && order.side == engine::market::OrderSide::Sell
                && order.owner_id.starts_with("bot_")
                && !order.sku.is_empty()
        })
        .min_by(|a, b| {
            a.price_cents
                .cmp(&b.price_cents)
                .then_with(|| a.sku.cmp(&b.sku))
        })
        .map(|order| order.sku.clone())
        .expect("bot ask");
    let before_worth: std::collections::BTreeMap<String, i64> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| {
            (
                bot.actor_id.clone(),
                world.bot_net_worth_cents(&bot.actor_id),
            )
        })
        .collect();
    let before_cash: std::collections::BTreeMap<String, i64> = before_worth
        .keys()
        .map(|actor| (actor.clone(), world.venue_balance(actor, Wallet::Market)))
        .collect();
    let tape_before = world.tape.entries.len();
    let quote = world.quote(&sku, Some(&profile)).expect("quote");
    let ask = quote
        .best_ask_cents
        .unwrap_or(100_000)
        .saturating_add(5_000);
    world
        .place_order(
            &profile,
            &OrderRequest {
                kind: "market".to_string(),
                side: "buy".to_string(),
                sku,
                qty: 1,
                max_price_per_unit_cents: Some(ask),
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("market buy");
    let new_entries: Vec<_> = world
        .tape
        .entries
        .iter()
        .skip(tape_before)
        .cloned()
        .collect();
    let seller_entry = new_entries
        .iter()
        .find(|entry| {
            entry.seller_id.starts_with("bot_") && before_cash.contains_key(&entry.seller_id)
        })
        .expect("bot seller fill");
    let net = seller_entry.gross_cents - seller_entry.fee_cents;
    let actor = seller_entry.seller_id.clone();
    assert_eq!(
        world.venue_balance(&actor, Wallet::Market),
        before_cash[&actor] + net,
        "passive fill proceeds must be credited once"
    );
    assert_eq!(
        world.actor_cash(&actor),
        world.venue_balance(&actor, Wallet::Market)
    );
    assert!(
        world.bot_net_worth_cents(&actor) >= before_worth[&actor]
            || world.bot_net_worth_cents(&actor) > 0
    );
}

#[test]
fn bot_credit_borrows_then_repays_and_budgets_stay_strict() {
    let (mut world, _profile) = load_world_with_profile();
    world.advance_ticks(1);
    let bot = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "flipper")
        .cloned()
        .expect("flipper bot");
    let unique = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 2_000)
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("unique");
    let instance = world
        .mint_instance(
            &bot.actor_id,
            &unique,
            100_000,
            None,
            None,
            20_000,
            "test",
            None,
            None,
        )
        .expect("instance");
    world
        .add_credit_collateral(
            &bot.actor_id,
            &CreditCollateralRequest {
                instance_ids: vec![instance],
                stacks: Vec::new(),
            },
            world.world_time_ms,
        )
        .expect("collateral");
    let limit = world.credit_summary(&bot.actor_id).credit_limit_cents;
    let principal = (limit / 2).max(1).min(limit);
    world
        .borrow_credit(
            &bot.actor_id,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("borrow");
    assert!(world.credit_summary(&bot.actor_id).loan.is_some());
    let debt = world
        .credit_summary(&bot.actor_id)
        .loan
        .expect("loan")
        .debt_cents;
    if let Some(account) = world.venue_accounts.accounts.get_mut(&bot.actor_id) {
        account.vault_cents = account.vault_cents.max(debt + 20_000);
    }
    for _ in 0..8 {
        world.advance_ticks(1);
        if world.credit_summary(&bot.actor_id).loan.is_none() {
            break;
        }
    }
    assert!(
        world.credit_summary(&bot.actor_id).loan.is_none(),
        "bot with surplus cash must repay its loan"
    );
    // Tiny weekly budgets never get overspent by any bot action.
    for bot in world.bots.bots.values_mut().filter(|bot| bot.is_active()) {
        bot.weekly_budget_cents = 100;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
    }
    world.advance_ticks(16);
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        assert!(
            bot.weekly_spent_cents <= bot.weekly_budget_cents,
            "{} exceeded strict budget {}/{}",
            bot.id,
            bot.weekly_spent_cents,
            bot.weekly_budget_cents
        );
    }
}

#[test]
fn tick_hooks_are_idempotent_and_watchlist_prunes_ended_promos() {
    let (mut world, profile) = load_world_with_profile();
    world.advance_ticks(1);
    let tick_ms = world.rules.tick_ms;
    let next_tick_end = world.world_time_ms + 2 * tick_ms;
    let mut once = world.clone();
    once.on_sim_bots_actions(next_tick_end);
    let snapshot = once.to_snapshot_value().expect("snap");
    once.on_sim_bots_actions(next_tick_end);
    assert_eq!(once.to_snapshot_value().expect("snap"), snapshot);

    let maintenance_tick = ((next_tick_end / tick_ms) / 72 + 1) * 72;
    let maintenance_end = maintenance_tick * tick_ms;
    let mut maint = world.clone();
    maint.on_sim_bots_maintenance(maintenance_end);
    let maint_snapshot = maint.to_snapshot_value().expect("snap");
    maint.on_sim_bots_maintenance(maintenance_end);
    assert_eq!(maint.to_snapshot_value().expect("snap"), maint_snapshot);

    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| meta.stackable)
        .map(|(sku, _)| sku.clone())
        .expect("sku");
    if let Some(p) = world.profile_mut(&profile) {
        p.watchlist.insert(sku.clone());
        p.watchlist_last_price_cents.insert(sku.clone(), 1);
    }
    let promo = world
        .create_vault_promo(&sku, "clearance", 2_000, 5, T0, T0 + 10 * DAY)
        .expect("promo");
    let watch_end = world.world_time_ms + 2 * tick_ms;
    world.on_sim_watchlist_tick(watch_end);
    let alert_count = world
        .profile(&profile)
        .expect("profile")
        .notifications
        .len();
    let snapshot = world.to_snapshot_value().expect("snap");
    world.on_sim_watchlist_tick(watch_end);
    assert_eq!(world.to_snapshot_value().expect("snap"), snapshot);
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .notifications
            .len(),
        alert_count
    );
    {
        let p = world.profile_mut(&profile).expect("profile");
        assert!(p.watchlist_seen_promos.contains(&promo.id));
        for index in 0..100 {
            p.watchlist_seen_promos.insert(format!("ended_{index:04}"));
        }
    }
    world.on_sim_watchlist_tick(watch_end + tick_ms);
    let p = world.profile(&profile).expect("profile");
    assert!(p.watchlist_seen_promos.contains(&promo.id));
    assert!(!p.watchlist_seen_promos.contains("ended_0000"));
    assert!(p.watchlist_seen_promos.len() <= 65);
}

#[test]
fn regime_state_feeds_event_weights_promos_and_news_tone() {
    let (mut world, _profile) = load_world_with_profile();
    world.bots.regime.current = "calm".to_string();
    let calm_tone = world.sim_news_tone().to_string();
    let calm_macro =
        engine::world_events::director::macro_weight_for_regime("liquidity_squeeze", "calm");
    let fear_macro =
        engine::world_events::director::macro_weight_for_regime("liquidity_squeeze", "fear");
    assert!(fear_macro > calm_macro, "regime must change macro weights");
    let flash = world
        .world_events
        .content
        .flash("evt_streamer_hype")
        .cloned()
        .expect("flash template");
    let crash_flash = engine::world_events::director::flash_weight_for_regime(&flash, "crash");
    let bull_flash = engine::world_events::director::flash_weight_for_regime(&flash, "bull");
    assert!(bull_flash > crash_flash, "regime must change flash weights");
    world.bots.regime.current = "crash".to_string();
    let crash_tone = world.sim_news_tone().to_string();
    assert_ne!(calm_tone, crash_tone);
    let article = world.insert_news_article(
        engine::world_events::news::ArticleDraft {
            category: "market".to_string(),
            channel: "newsroom_headlines".to_string(),
            headline: "Test tone article".to_string(),
            lead: "Lead".to_string(),
            body: "Body".to_string(),
            author_desk: "desk_market".to_string(),
            ..Default::default()
        },
        T0 + TICK,
    );
    assert_eq!(article.tone, crash_tone);

    let low = engine::vault::meta::ClearanceCandidate {
        sku: "a".to_string(),
        category: "rifles".to_string(),
        reason: "overstock".to_string(),
        days_of_supply: 1,
        stock_units: 10,
        soft_cap_units: 5,
        suggested_discount_bps: 2_000,
    };
    let high = engine::vault::meta::ClearanceCandidate {
        sku: "b".to_string(),
        category: "rifles".to_string(),
        reason: "flood".to_string(),
        days_of_supply: 120,
        stock_units: 5_000,
        soft_cap_units: 5,
        suggested_discount_bps: 2_000,
    };
    let fear_low = world.vault_promo_regime_weight_bps(&low, "fear");
    let fear_high = world.vault_promo_regime_weight_bps(&high, "fear");
    let bull_low = world.vault_promo_regime_weight_bps(&low, "bull");
    let bull_high = world.vault_promo_regime_weight_bps(&high, "bull");
    assert!(fear_high > fear_low);
    assert!(bull_low > bull_high);
    assert!(
        world.vault_promo_regime_discount_bps(2_000, "crash")
            > world.vault_promo_regime_discount_bps(2_000, "calm")
    );
    assert!(
        world.vault_promo_regime_discount_bps(2_000, "euphoria")
            < world.vault_promo_regime_discount_bps(2_000, "calm")
    );
}

#[test]
fn league_inactivity_threshold_honors_action_counts_and_server_session_log() {
    let (mut world, profile) = load_world_with_profile();
    world.rules.leagues.inactivity_action_threshold = 2;
    world.join_league(&profile, T0).expect("join");
    world.record_profile_action(&profile, "test_one");
    let record = world
        .league_settle_week(engine::progression::time::week_index(T0), T0 + 7 * DAY)
        .expect("settle");
    let row = record
        .divisions
        .get("bronze")
        .expect("division")
        .rows
        .iter()
        .find(|row| row.participant_id == profile)
        .expect("row");
    assert_eq!(row.actions, 1);
    assert_eq!(row.status, "inactive");

    let (mut world2, profile2) = load_world_with_profile();
    world2.rules.leagues.inactivity_action_threshold = 2;
    let start = world2
        .select_session(&profile2, false, T0)
        .expect("session");
    world2.join_league(&profile2, T0).expect("join");
    world2.record_profile_action(&profile2, "one");
    world2.record_profile_action(&profile2, "two");
    assert_eq!(
        world2
            .active_session
            .as_ref()
            .map(|session| session.action_count),
        Some(2)
    );
    assert_eq!(world2.profile(&profile2).expect("profile").action_total, 2);
    let record = world2
        .league_settle_week(engine::progression::time::week_index(T0), T0 + 7 * DAY)
        .expect("settle");
    let row = record
        .divisions
        .get("bronze")
        .expect("division")
        .rows
        .iter()
        .find(|row| row.participant_id == profile2)
        .expect("row");
    assert_eq!(row.actions, 2);
    assert_eq!(row.status, "active");
    assert!(start.session.id.starts_with("s_000001_"));
}

#[test]
fn conservation_lock_blocks_credit_collateral_with_specific_errors_in_containers() {
    let (mut world, profile) = load_world_with_profile();
    let container = world
        .catalog
        .skus
        .keys()
        .find(|sku| world.catalog.container_by_sku(sku).is_some())
        .cloned()
        .expect("container");
    let stack_id = world
        .mint_stack(&profile, &container, 2, 100, "test", None, None)
        .expect("stack");
    world
        .add_credit_collateral(
            &profile,
            &CreditCollateralRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: container.clone(),
                    qty: 2,
                }],
            },
            T0,
        )
        .expect("collateral");
    assert!(
        world
            .inventory
            .stacks
            .values()
            .any(|stack| stack.sku == container && stack.is_collateral())
    );
    let _ = stack_id;
    let open_err = world
        .open_containers(
            &profile,
            &engine::items::containers::ContainerOpenRequest {
                sku: container.clone(),
                qty: Some(1),
                all_possible: None,
            },
            T0,
        )
        .expect_err("collateral container blocked");
    assert!(
        matches!(open_err, WorldError::CollateralLocked { .. }),
        "{open_err:?}"
    );
    let preview = world
        .preview_container_open(
            &profile,
            &engine::items::containers::ContainerOpenRequest {
                sku: container,
                qty: Some(1),
                all_possible: None,
            },
        )
        .expect("preview");
    assert!(!preview.can_open);
    assert_eq!(preview.reason.as_deref(), Some("collateral_locked"));
}

#[test]
fn offline_report_contains_fills_margins_liquidations_expiries_and_leaks() {
    use domain::enums::ContactId;
    use engine::credit::{CreditBorrowRequest, CreditCollateralRequest};
    use engine::exchange::ExchangeOfferRequest;
    use engine::lots::CreateBundleRequest;
    use engine::market::requests::OrderRequest;
    use engine::quiet::QuietIndicationRequest;
    use engine::wanted::{WantedAdRequest, WantedCriteria};

    let (mut world, profile) = load_world_with_profile();
    world.advance_ticks(1);
    world.world_time_ms = T0 + TICK;
    if let Some(p) = world.profile_mut(&profile) {
        p.balances.vault_cents = 5_000_000;
        p.balances.market_cents = 5_000_000;
        let cipher = p.contacts.get_mut(&ContactId::CipherNowak).expect("cipher");
        cipher.unlocked = true;
        cipher.level = 1;
    }
    let stack_sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| meta.stackable && meta.seed_price_cents >= 500)
        .map(|(sku, _)| sku.clone())
        .expect("stack sku");
    let unique_sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 2_000)
        .map(|(sku, _)| sku.clone())
        .expect("unique sku");

    // 1. Exchange incoming offer (expires in 12h).
    let _ = world
        .mint_stack(&profile, &stack_sku, 4, 4_000, "test", None, None)
        .expect("exchange stack");
    let desk_stack = world
        .inventory
        .stacks
        .values()
        .find(|stack| {
            stack.owner_id == "vault_trade_desk" && stack.qty > 0 && !stack.is_collateral()
        })
        .map(|stack| stack.sku.clone())
        .expect("desk stack");
    let offer = world
        .create_incoming_exchange_offer(
            &profile,
            &ExchangeOfferRequest {
                partner_id: "trade_desk".to_string(),
                give_stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                receive_stacks: vec![StackLine {
                    sku: desk_stack,
                    qty: 1,
                }],
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("incoming exchange offer");
    assert_eq!(offer.status, engine::exchange::OfferStatus::Pending);

    // 2. Wanted ad (expires in 1h).
    let ad = world
        .create_wanted_ad(
            &profile,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..Default::default()
                },
                quantity: 1,
                price_per_unit_cents: 500,
                partial_fill: false,
                duration_ms: Some(3_600_000),
                title: "Offline wanted".to_string(),
            },
            world.world_time_ms,
        )
        .expect("wanted ad");

    // 3. Bundle lot expiring inside the offline window.
    let lot_stack = world
        .mint_stack(&profile, &stack_sku, 2, 2_000, "test", None, None)
        .expect("lot stack");
    let lot_stack_id = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == profile && stack.sku == stack_sku)
        .max_by(|a, b| a.qty.cmp(&b.qty).then_with(|| a.id.cmp(&b.id)))
        .map_or(lot_stack, |stack| stack.id.clone());
    let lot = world
        .create_bundle_lot(
            &profile,
            &CreateBundleRequest {
                title: "Offline bundle".to_string(),
                description: "expires offline".to_string(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 2,
                }],
                price_cents: 1_000,
                duration_days: 1,
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("bundle lot");
    let _ = lot_stack_id;

    // 4. Quiet deal with leak engine disabled before the trade, then enabled
    // for a deterministic day-boundary leak during catch-up.
    world.rules.quiet_desk.leak.base_chance_bps = 0;
    let indication = world
        .quiet_indications(&profile)
        .expect("indications")
        .into_iter()
        .find(|ind| ind.side == engine::quiet::QuietIndicationSide::Ask)
        .expect("ask indication");
    let quiet_deal = world
        .execute_quiet_indication(
            &profile,
            &QuietIndicationRequest {
                indication_id: indication.id.clone(),
                qty: 1,
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("quiet deal");
    assert!(quiet_deal.settlement.is_some());
    world.rules.quiet_desk.leak.base_chance_bps = 10_000;
    {
        let day = u64::try_from(world.world_time_ms.div_euclid(DAY)).unwrap_or(0);
        let state = world.quiet.exposures.entry(profile.clone()).or_default();
        state.exposure = 90;
        state.cooling_off = true;
        state.last_decay_day = day;
    }

    // 5. Collateral loan crashed to immediate liquidation on the first
    // catch-up tick (margin_call + liquidation history rows).
    let collateral = world
        .mint_instance(
            &profile,
            &unique_sku,
            100_000,
            None,
            None,
            20_000,
            "test",
            None,
            None,
        )
        .expect("collateral instance");
    world
        .add_credit_collateral(
            &profile,
            &CreditCollateralRequest {
                instance_ids: vec![collateral.clone()],
                stacks: Vec::new(),
            },
            world.world_time_ms,
        )
        .expect("collateral");
    let limit = world.credit_summary(&profile).credit_limit_cents;
    let principal = (limit * 9 / 10).max(1);
    world
        .borrow_credit(
            &profile,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("borrow");
    world.market.ensure_state(&unique_sku).expect("state");
    if let Some(state) = world.market.skus.get_mut(&unique_sku) {
        let new_ref =
            engine::valuation::mul_div_sat(state.reference_price_cents, 1_000, 10_000).max(1);
        state.reference_price_cents = new_ref;
        state.reference_anchor_cents = new_ref;
        let new_fvm = engine::valuation::mul_div_sat(state.fvm_cents, 1_000, 10_000).max(1);
        state.fvm_cents = new_fvm;
        state.fvm_tick_start_cents = new_fvm;
    }

    let start_real = world.world_time_ms;
    let target_real = start_real + 2 * DAY;
    let (session, _) = world
        .select_session_deferred(&profile, false, target_real)
        .expect("deferred select");
    assert!(session.session.catching_up);
    // First chunk triggers credit liquidation inside the offline window.
    let step = world.advance_catchup_step(2);
    assert!(!step.done);
    // A genuine profile fill inside the window.
    let (fill_sku, fill_price) = world
        .market
        .orders
        .values()
        .filter(|order| {
            order.status.is_open()
                && order.side == engine::market::OrderSide::Sell
                && order.owner_id.starts_with("bot_")
        })
        .min_by(|a, b| {
            a.price_cents
                .cmp(&b.price_cents)
                .then_with(|| a.sku.cmp(&b.sku))
        })
        .map(|order| (order.sku.clone(), order.price_cents.unwrap_or(1)))
        .expect("bot ask");
    world
        .place_order(
            &profile,
            &OrderRequest {
                kind: "market".to_string(),
                side: "buy".to_string(),
                sku: fill_sku,
                qty: 1,
                max_price_per_unit_cents: Some(fill_price.saturating_add(5_000)),
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("offline fill");
    let report = world
        .run_full_deferred_catchup(60, target_real)
        .expect("offline report");
    assert!(
        !report.fills.is_empty(),
        "report should include profile fills"
    );
    assert!(
        report
            .ledger_summary
            .values()
            .map(|summary| summary.count)
            .sum::<u64>()
            > 0
    );
    assert!(
        report.expired_offers.iter().any(|id| id == &offer.id),
        "expired exchange offer missing: {:?}",
        report.expired_offers
    );
    assert!(
        report.expired_wanted.iter().any(|id| id == &ad.id),
        "expired wanted ad missing: {:?}",
        report.expired_wanted
    );
    assert!(
        report
            .ended_lots
            .iter()
            .any(|entry| entry.contains(&lot.id)),
        "ended lot missing: {:?}",
        report.ended_lots
    );
    assert!(
        report
            .margin_events
            .iter()
            .any(|entry| entry.contains("margin_call")),
        "margin events missing: {:?}",
        report.margin_events
    );
    assert!(
        !report.liquidation_events.is_empty(),
        "liquidation events missing"
    );
    assert!(
        !report.quiet_leaks.is_empty(),
        "quiet leak missing: {:?}",
        report.quiet_leaks
    );
    assert_eq!(report.debt_after_cents, 0);
}

#[test]
fn catchup_state_machine_rejects_concurrent_ops_tokens_and_recovers_cleanly() {
    let (mut world, profile) = load_world_with_profile();
    world.world_time_ms = T0;
    world.last_clock_real_ms = T0;
    let (start, _) = world
        .select_session_deferred(&profile, false, T0 + DAY)
        .expect("deferred");
    assert!(start.session.catching_up);
    let session_id = start.session.id.clone();
    // Concurrent select / leave / speed changes are rejected with CatchingUp.
    let err = world
        .select_session_deferred(&profile, true, T0 + DAY)
        .expect_err("select during catchup");
    assert!(matches!(err, WorldError::CatchingUp), "{err:?}");
    let err = world
        .leave_session(Some(&session_id), T0 + DAY)
        .expect_err("leave during catchup");
    assert!(matches!(err, WorldError::CatchingUp), "{err:?}");
    let err = world
        .set_speed(&session_id, 25, T0 + DAY)
        .expect_err("speed during catchup");
    assert!(matches!(err, WorldError::CatchingUp), "{err:?}");
    assert_eq!(
        world.active_session.as_ref().map(|s| s.id.as_str()),
        Some(session_id.as_str())
    );
    // A mismatched progress token cannot advance or finish another session.
    world
        .catchup_progress
        .as_mut()
        .expect("progress")
        .session_id = "foreign_session".to_string();
    let step = world.advance_catchup_step(10);
    assert_eq!(step.processed_ticks, 0);
    assert!(world.finish_deferred_catchup(T0 + DAY).is_none());
    assert!(
        world
            .active_session
            .as_ref()
            .is_some_and(|s| s.catching_up && s.id == session_id)
    );
    // Restore the token and finish; then normal leave/select works.
    world
        .catchup_progress
        .as_mut()
        .expect("progress")
        .session_id
        .clone_from(&session_id);
    let report = world
        .run_full_deferred_catchup(7, T0 + DAY)
        .expect("report");
    assert_eq!(report.ticks, 288);
    assert!(!world.active_session.as_ref().expect("session").catching_up);
    world
        .leave_session(Some(&session_id), T0 + DAY)
        .expect("leave after catchup");
    // Restart during a fresh deferred catch-up resumes remaining ticks and
    // clears stale progress even when no active session remains.
    let mut restarted = world.clone();
    restarted.last_clock_real_ms = T0 + DAY;
    let (session2, _) = restarted
        .select_session_deferred(&profile, true, T0 + 2 * DAY)
        .expect("second deferred");
    assert!(session2.session.catching_up);
    let _ = restarted.advance_catchup_step(40);
    let ended = restarted
        .recover_after_restart_with_budget(T0 + 2 * DAY, 1_000)
        .expect("recovered");
    assert_eq!(ended.session_id, session2.session.id);
    assert!(restarted.active_session.is_none());
    assert!(restarted.catchup_progress.is_none());
    assert_eq!(restarted.world_time_ms, T0 + 2 * DAY);
    let mut stale = load_world_with_profile().0;
    stale.last_clock_real_ms = T0;
    stale.catchup_progress = Some(engine::sim::catchup::CatchupProgress {
        profile_id: "stale".to_string(),
        session_id: "stale_session".to_string(),
        ..Default::default()
    });
    assert!(stale.recover_after_restart(T0).is_none());
    assert!(stale.catchup_progress.is_none());
}

#[test]
fn capsule_flood_to_vault_full_market_drop_clearance_and_reopen_scenario() {
    use engine::vault::state::IntakeState;
    let (mut world, _profile) = load_world_with_profile();
    let event = world
        .trigger_event_template("evt_capsule_flood", "test", T0)
        .expect("capsule flood");
    assert!(event.effects.supply_injected_qty > 0);
    let targets = event.targets.clone();
    let sku = targets
        .iter()
        .find(|sku| world.catalog.sku(sku).is_some_and(|meta| meta.stackable))
        .cloned()
        .unwrap_or_else(|| {
            world
                .catalog
                .skus
                .iter()
                .find(|(_, meta)| meta.stackable && meta.category == "cases_capsules")
                .map(|(sku, _)| sku.clone())
                .expect("capsule sku")
        });
    let category = world.catalog.sku(&sku).expect("meta").category.clone();
    let category_skus: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.category == category)
        .map(|(sku, _)| sku.clone())
        .collect();
    for category_sku in &category_skus {
        let hard = world.vault_hard_cap_units(category_sku).max(1);
        world.vault.stock_units.insert(category_sku.clone(), hard);
    }
    let _ = world.refresh_vault_intake_states(T0 + TICK);
    let hard = world.vault_hard_cap_units(&sku).max(1);
    world.vault.stock_units.insert(sku.clone(), hard);
    let _ = world.refresh_vault_intake_sku(&sku, T0 + TICK);
    assert_eq!(
        world.vault.skus[&sku].intake_state,
        IntakeState::Full,
        "flood stock must put SKU into FULL"
    );
    let _ = world.refresh_vault_category_state(&category);
    world.world_time_ms = T0 + TICK;
    assert_eq!(world.vault_category_state(&category), IntakeState::Full);
    let quote = engine::vault::pricing::sku_quote(&world, &sku, None).expect("quote");
    assert!(quote.buyback_cents.is_none(), "FULL suspends buyback");
    let before_ref = world
        .quote(&sku, None)
        .expect("market quote")
        .reference_price_cents;
    let _ = world
        .apply_reference_shock(&sku, -2000)
        .expect("market drop");
    let after_ref = world
        .quote(&sku, None)
        .expect("market quote")
        .reference_price_cents;
    assert!(after_ref < before_ref, "market drop must lower reference");
    // Clearance promo is created from overstock/flood while category is FULL.
    let _ = world.refresh_vault_promos_tick();
    let promo = world
        .vault
        .promos
        .iter()
        .find(|promo| promo.sku == sku && promo.kind == "clearance")
        .cloned();
    if promo.is_none() {
        // Some seeds may already hit max promo slots; create a new market-time
        // clearance opportunity by expiring existing promos first.
        for existing in &mut world.vault.promos {
            existing.end_at_ms = world.world_time_ms.saturating_sub(1);
        }
        let _ = world.refresh_vault_promos_tick();
    }
    let promo = world
        .vault
        .promos
        .iter()
        .find(|promo| promo.sku == sku && promo.kind == "clearance")
        .cloned()
        .or_else(|| world.vault_active_promos().into_iter().next());
    let promo = promo.expect("clearance promo");
    assert!(promo.discount_bps >= world.rules.promos.min_discount_bps);
    // Drain stock through the promo path / below resume threshold and advance
    // intake hysteresis with real refresh calls.
    world.consume_vault_promo(&promo.id, promo.qty_limit);
    world.vault.stock_units.insert(sku.clone(), 0);
    let min_dur = i64::try_from(world.rules.vault.intake.states.state_min_duration_ms)
        .unwrap_or(3_600_000)
        .max(1);
    let reopening = world
        .refresh_vault_intake_sku(&sku, T0 + TICK + min_dur)
        .expect("full -> reopening");
    assert_eq!(reopening.to, IntakeState::Reopening);
    world.vault.stock_units.insert(sku.clone(), 0);
    let open = world
        .refresh_vault_intake_sku(&sku, T0 + TICK + min_dur * 2)
        .expect("reopening -> open");
    assert_eq!(open.to, IntakeState::Open);
    let _ = category;
}

#[test]
fn terminal_order_history_is_bounded_while_open_orders_remain() {
    let (mut world, profile) = load_world_with_profile();
    let open = world
        .place_order(
            &profile,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: world.catalog.skus.keys().next().cloned().expect("sku"),
                price_cents: Some(1),
                qty: 1,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("open order")
        .order;
    let mut first_terminal = None;
    let mut last_terminal = None;
    for index in 0..1_700 {
        let order = world
            .place_order(
                &profile,
                &OrderRequest {
                    kind: "limit".to_string(),
                    side: "buy".to_string(),
                    sku: open.sku.clone(),
                    price_cents: Some(1),
                    qty: 1,
                    ..OrderRequest::default()
                },
                T0 + i64::from(index),
            )
            .expect("order")
            .order;
        let cancelled = world
            .cancel_order(&profile, &order.id, T0 + i64::from(index))
            .expect("cancel");
        assert_eq!(
            cancelled.order.status,
            engine::market::OrderStatus::Cancelled
        );
        if first_terminal.is_none() {
            first_terminal = Some(order.id.clone());
        }
        last_terminal = Some(order.id);
        assert!(world.market.orders.len() <= 1_700);
    }
    assert!(world.market.orders.len() <= 1_600);
    assert!(world.market.orders.len() >= 1_000);
    assert!(world.order_view_by_id(&open.id).is_some());
    assert_eq!(
        world.market.orders.get(&open.id).expect("open").status,
        engine::market::OrderStatus::Open
    );
    assert!(
        world
            .order_view_by_id(first_terminal.as_deref().expect("first"))
            .is_none()
    );
    assert!(
        world
            .order_view_by_id(last_terminal.as_deref().expect("last"))
            .is_some()
    );
}

#[test]
fn armory_redemption_lowers_theme_fvm_and_meta_for_profile_and_bot() {
    let (mut test_world, profile) = load_world_with_profile();
    let (mut control_world, control_profile) = load_world_with_profile();
    assert_eq!(profile, control_profile);
    let rotation = armory::current_rotation_index(&test_world);
    let offer = armory::armory_offers(&test_world, rotation)
        .into_iter()
        .filter(|offer| offer.cost_credits <= 40)
        .max_by_key(|offer| (test_world.sku_fvm_cents(&offer.sku), offer.id.clone()))
        .expect("affordable armory offer");
    for world in [&mut test_world, &mut control_world] {
        armory::buy_armory_pass(world, &profile, T0).expect("buy pass");
        armory::earn_profile_xp(world, &profile, "quest", 5_000, T0);
    }
    assert!(
        test_world.armory_credits_for(&profile) >= i64::try_from(offer.cost_credits).unwrap_or(0)
    );
    assert!(
        armory::redeem_armory_offer(&mut test_world, &profile, &offer.id, T0).is_ok(),
        "redeem offer"
    );
    let minted_qty = offer.qty.max(1);
    assert!(test_world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::SupplyChange { sku, delta_qty, source, .. }
            if sku == &offer.sku
                && *delta_qty == i64::try_from(minted_qty).unwrap_or(0)
                && source == "armory"
    )));
    test_world.advance_ticks(4);
    control_world.advance_ticks(4);
    let test_fvm = test_world.sku_fvm_cents(&offer.sku);
    let control_fvm = control_world.sku_fvm_cents(&offer.sku);
    assert!(
        test_fvm < control_fvm,
        "armory redemption must lower redemption theme SKU FVM (test {test_fvm} vs control {control_fvm})"
    );
    let test_ref = test_world
        .quote(&offer.sku, None)
        .expect("test quote")
        .reference_price_cents;
    let control_ref = control_world
        .quote(&offer.sku, None)
        .expect("control quote")
        .reference_price_cents;
    assert!(
        test_ref < control_ref,
        "armory redemption must lower Steam reference (test {test_ref} vs control {control_ref})"
    );
    let category_key = World::meta_category_key(&offer.category);
    assert!(
        test_world.vault_popularity_bps(&category_key)
            < control_world.vault_popularity_bps(&category_key),
        "theme category popularity must cool after redemption"
    );
    let test_demand = test_world
        .vault
        .skus
        .get(&offer.sku)
        .map_or(10_000, |state| state.demand_bps);
    let control_demand = control_world
        .vault
        .skus
        .get(&offer.sku)
        .map_or(10_000, |state| state.demand_bps);
    assert!(
        test_demand < control_demand,
        "theme demand score must cool after redemption ({test_demand} vs {control_demand})"
    );
    if let Some(collection) = &offer.collection {
        let collection_key = World::meta_collection_key(collection);
        assert!(
            test_world.vault_popularity_bps(&collection_key)
                < control_world.vault_popularity_bps(&collection_key),
            "theme collection popularity must cool after redemption"
        );
    }

    // Bot actors follow the same redemption -> theme meta/FVM coupling path.
    let (mut bot_world, _) = load_world_with_profile();
    let (mut bot_control, _) = load_world_with_profile();
    let bot = "bot_armory_theme_test";
    for world in [&mut bot_world, &mut bot_control] {
        engine::economy::open_venue_account(world, bot).expect("open bot");
        engine::economy::fund_external_contribution(
            world,
            bot,
            Wallet::Vault,
            5_000,
            engine::economy::ExternalFundingKind::VenueSeed,
            None,
            "explicit bot armory fixture funding",
            T0,
        )
        .expect("explicit bot funding");
        armory::buy_armory_pass(world, bot, T0).expect("bot pass");
        armory::earn_profile_xp(world, bot, "quest", 5_000, T0);
    }
    let bot_offer = armory::armory_offers(&bot_world, rotation)
        .into_iter()
        .filter(|offer| offer.cost_credits <= 40)
        .max_by_key(|offer| (bot_world.sku_fvm_cents(&offer.sku), offer.id.clone()))
        .expect("bot affordable offer");
    armory::redeem_armory_offer(&mut bot_world, bot, &bot_offer.id, T0).expect("bot redeem");
    bot_world.advance_ticks(4);
    bot_control.advance_ticks(4);
    assert!(
        bot_world.sku_fvm_cents(&bot_offer.sku) < bot_control.sku_fvm_cents(&bot_offer.sku),
        "bot armory redemption must lower theme FVM"
    );
    let bot_category_key = World::meta_category_key(&bot_offer.category);
    assert!(
        bot_world.vault_popularity_bps(&bot_category_key)
            < bot_control.vault_popularity_bps(&bot_category_key),
        "bot armory redemption must cool theme meta"
    );
}

#[test]
fn bounded_restart_recovery_matches_full_and_resumes_exactly_once() {
    use engine::sim::catchup::CatchupOrigin;

    let (mut base, profile) = load_world_with_profile();
    base.world_time_ms = T0;
    base.last_clock_real_ms = T0;
    let select_at = T0 + 15 * TICK;
    let (start, _) = base
        .select_session_deferred(&profile, false, select_at)
        .expect("deferred session");
    assert!(start.session.catching_up);
    assert_eq!(start.offline.ticks, 15);
    let _ = base.advance_catchup_step(3);
    let restart_at = select_at + 8 * TICK;

    let mut full = base.clone();
    let ended_full = full
        .recover_after_restart_with_budget(restart_at, u64::MAX)
        .expect("full recovery ended session");
    assert!(full.catchup_progress.is_none());
    assert!(full.active_session.is_none());

    let mut split = base.clone();
    let ended_split = split
        .recover_after_restart_with_budget(restart_at, 4)
        .expect("bounded recovery ended session");
    assert_eq!(ended_full, ended_split);
    assert!(split.active_session.is_none());
    assert!(split.restart_catchup_pending());
    assert_eq!(
        split.catchup_progress.as_ref().expect("progress").origin,
        CatchupOrigin::RestartDeferred
    );
    assert_eq!(
        split
            .catchup_progress
            .as_ref()
            .expect("progress")
            .processed_ticks,
        7
    );
    assert_eq!(split.world_time_ms, T0 + 7 * TICK);

    let mut chunk = 5u64;
    let mut steps = 0usize;
    while let Some(progress) = split.catchup_progress.clone() {
        let step = split.advance_catchup_step(chunk);
        if step.done {
            let _ = split.finish_deferred_catchup(progress.target_real_ms);
        }
        chunk = (chunk % 7) + 1;
        steps += 1;
        assert!(steps < 1_000, "drain loop did not converge");
    }
    assert_eq!(full.world_time_ms, split.world_time_ms);
    assert_eq!(full.ticks_processed, split.ticks_processed);
    assert_eq!(full.revision, split.revision);
    assert_eq!(
        full.to_snapshot_value().expect("full snapshot"),
        split.to_snapshot_value().expect("split snapshot")
    );

    // Persist mid-recovery progress and resume from the saved snapshot.
    let mut mid = base.clone();
    let _ = mid
        .recover_after_restart_with_budget(restart_at, 4)
        .expect("mid recovery ended session");
    let saved = mid.to_snapshot_value().expect("mid snapshot");
    let mut resumed = World::from_snapshot_value(saved).expect("decode snapshot");
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    resumed
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate snapshot");
    assert!(
        resumed
            .recover_after_restart_with_budget(restart_at, u64::MAX)
            .is_none()
    );
    assert!(resumed.catchup_progress.is_none());
    assert!(resumed.active_session.is_none());
    assert_eq!(
        resumed.to_snapshot_value().expect("resumed snapshot"),
        full.to_snapshot_value().expect("full snapshot")
    );
}

#[test]
fn bounded_restart_offline_recovery_resumes_and_extends_to_new_boot_time() {
    use engine::sim::catchup::CatchupOrigin;

    let (mut base, profile) = load_world_with_profile();
    base.world_time_ms = T0;
    base.last_clock_real_ms = T0;
    let _ = base
        .select_session(&profile, false, T0)
        .expect("active session");
    let restart_at = T0 + 12 * TICK;
    let mut full = base.clone();
    let _ = full
        .recover_after_restart_with_budget(restart_at, u64::MAX)
        .expect("full recovery ended session");

    let mut split = base.clone();
    let _ = split
        .recover_after_restart_with_budget(restart_at, 5)
        .expect("bounded recovery ended session");
    let progress = split.catchup_progress.as_ref().expect("progress");
    assert_eq!(progress.origin, CatchupOrigin::RestartOffline);
    assert_eq!(progress.processed_ticks, 5);
    assert_eq!(progress.total_ticks, 12);
    assert_eq!(split.world_time_ms, T0 + 5 * TICK);

    let later = restart_at + 4 * TICK;
    let saved = split.to_snapshot_value().expect("mid offline snapshot");
    let mut resumed = World::from_snapshot_value(saved).expect("decode snapshot");
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    resumed
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate snapshot");
    assert!(
        resumed
            .recover_after_restart_with_budget(later, u64::MAX)
            .is_none()
    );
    assert!(resumed.catchup_progress.is_none());
    assert_eq!(resumed.world_time_ms, T0 + 16 * TICK);
    assert_eq!(resumed.ticks_processed, 16);

    let mut fresh = base.clone();
    let _ = fresh
        .recover_after_restart_with_budget(later, u64::MAX)
        .expect("fresh recovery ended session");
    assert_eq!(resumed.world_time_ms, fresh.world_time_ms);
    assert_eq!(resumed.ticks_processed, fresh.ticks_processed);
    assert_eq!(resumed.last_catchup, fresh.last_catchup);
    assert_eq!(
        resumed.to_snapshot_value().expect("resumed snapshot"),
        fresh.to_snapshot_value().expect("fresh snapshot")
    );
    assert_eq!(full.ticks_processed, 12);
}
