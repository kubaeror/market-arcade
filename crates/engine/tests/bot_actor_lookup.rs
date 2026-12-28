//! Task A3.2: hot bot actor lookups resolve through the actor index with the
//! same exact-actor semantics and fallbacks as the previous linear scans.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::{Difficulty, Wallet};
use engine::WorldError;
use engine::credit::{InsurancePolicyRequest, InterbankLoan, InterbankOfferRequest};
use engine::economy::{
    ExternalFundingKind, OwnershipShare, ensure_funded_venue_seed_account,
    fund_external_contribution, open_venue_account, post_fee_to_house,
};
use engine::ledger::LedgerKind;
use engine::sim::bots::BotFirm;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const DAY_MS: i64 = 86_400_000;

fn world_with_bots() -> World {
    let (mut world, _catalog) = common::market_world(T0);
    world.world_time_ms = T0;
    world.ensure_bots_initialized(T0);
    world
}

fn manual_bot(firm_id: &str, actor_id: &str, archetype: &str) -> BotFirm {
    BotFirm {
        id: firm_id.to_string(),
        actor_id: actor_id.to_string(),
        name: firm_id.to_string(),
        archetype: archetype.to_string(),
        status: "active".to_string(),
        ..BotFirm::default()
    }
}

fn active_bot(world: &World) -> BotFirm {
    world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype != "market_maker")
        .cloned()
        .expect("active bot")
}

fn other_active_bot(world: &World, exclude_firm: &str) -> BotFirm {
    world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype != "market_maker" && bot.id != exclude_firm)
        .cloned()
        .expect("second active bot")
}

fn ensure_venue_account(world: &mut World, actor: &str) {
    if !world.venue_accounts.accounts.contains_key(actor) {
        open_venue_account(world, actor).expect("venue account");
    }
    world
        .market
        .actor_cash
        .entry(actor.to_string())
        .or_insert(0);
}

fn set_vault(world: &mut World, actor: &str, cents: i64) {
    ensure_venue_account(world, actor);
    if let Some(account) = world.venue_accounts.accounts.get_mut(actor) {
        account.vault_cents = cents;
    }
}

fn fund_profile(world: &mut World, profile: &str, cents: i64) {
    fund_external_contribution(
        world,
        profile,
        Wallet::Vault,
        cents,
        ExternalFundingKind::ExternalTopUp,
        None,
        "bot actor lookup test funding",
        T0,
    )
    .expect("fund profile");
}

fn insert_active_loan(world: &mut World, loan_id: &str, borrower: &str, lender: &str) {
    world.credit.interbank.loans.insert(
        loan_id.to_string(),
        InterbankLoan {
            id: loan_id.to_string(),
            offer_id: None,
            lender_actor: lender.to_string(),
            borrower_actor: borrower.to_string(),
            principal_cents: 100_000,
            accrued_interest_cents: 0,
            daily_rate_bps: 100,
            opened_at_ms: T0,
            last_accrual_ms: T0,
            due_at_ms: T0 + 30 * DAY_MS,
            accrual_remainder: 0,
            total_interest_accrued_cents: 0,
            total_interest_paid_cents: 0,
            total_principal_repaid_cents: 0,
            collateral_instances: Vec::new(),
            collateral_stacks: Vec::new(),
            status: "active".to_string(),
            closed_at_ms: None,
            written_off_cents: 0,
        },
    );
}

fn enable_interbank(world: &mut World) {
    let cfg = &mut world.rules.credit.interbank;
    cfg.enabled = true;
    cfg.require_collateral = false;
    cfg.min_daily_rate_bps = 10;
    cfg.max_daily_rate_bps = 1_000;
    cfg.max_risk_premium_bps = 300;
    cfg.max_ltv_bps = 6_000;
    cfg.liquidation_ltv_bps = 8_000;
    cfg.max_tenor_days = 30;
    cfg.min_principal_cents = 1_000;
    cfg.max_principal_cents = 1_000_000;
    cfg.house_fee_bps = 0;
    cfg.max_offers_per_lender = 8;
    cfg.max_open_loans_per_lender = 8;
    cfg.max_open_loans_per_borrower = 4;
}

fn enable_insurance(world: &mut World) {
    let ins = &mut world.rules.credit.insurance;
    ins.enabled = true;
    ins.min_coverage_cents = 1_000;
    ins.max_coverage_cents = 5_000_000;
    ins.premium_rate_bps = 500;
    ins.min_premium_cents = 100;
    ins.default_term_days = 30;
    ins.max_term_days = 90;
    ins.max_active_policies_per_actor = 8;
    ins.max_policies = 1_024;
    ins.max_default_auctions = 1_024;
    ins.default_auction_duration_ms = 21_600_000;
    ins.default_auction_discount_bps = 1_500;
}

fn interbank_request() -> InterbankOfferRequest {
    InterbankOfferRequest {
        amount_cents: 10_000,
        daily_rate_bps: 100,
        tenor_days: 7,
        max_ltv_bps: None,
    }
}

#[test]
fn agent_financials_preserves_exact_bot_alias_and_non_bot_semantics() {
    let mut world = world_with_bots();
    let bot = active_bot(&world);
    let actor = bot.actor_id.clone();
    let stored = world.bots.bots.get_mut(&bot.id).expect("stored bot");
    stored.fees_cents = 123;
    stored.weekly_budget_cents = 456;

    let fin = world.agent_financials(&actor).expect("bot financials");
    assert_eq!(fin.fees_cents, 123);
    assert_eq!(fin.weekly_budget_cents, 456);

    // Firm id alias still resolves to the owning bot.
    let alias = bot.id.clone();
    ensure_venue_account(&mut world, &alias);
    let alias_fin = world.agent_financials(&alias).expect("alias financials");
    assert_eq!(alias_fin.fees_cents, 123);
    assert_eq!(alias_fin.weekly_budget_cents, 456);

    // Former bot actor no longer resolves as a live bot.
    let former_bot = other_active_bot(&world, &bot.id);
    let former_actor = former_bot.actor_id.clone();
    world
        .bots
        .bots
        .get_mut(&former_bot.id)
        .expect("former stored bot")
        .fees_cents = 999;
    assert!(world.retire_agent(&former_bot.id, T0 + 1_000));
    ensure_venue_account(&mut world, &former_actor);
    let former_fin = world
        .agent_financials(&former_actor)
        .expect("former venue financials");
    assert_eq!(former_fin.fees_cents, 0);
    assert_eq!(former_fin.weekly_budget_cents, 0);
    assert_eq!(
        world.firm_id_for_actor_alias(&former_actor).as_deref(),
        Some(former_bot.id.as_str()),
        "archive alias resolution remains intact"
    );

    // Manually inserted unindexed bot still resolves through the fallback scan.
    let manual_actor = "bot_manual_unindexed_a32";
    let mut manual = manual_bot("firm_manual_unindexed_a32", manual_actor, "flipper");
    manual.fees_cents = 77;
    manual.weekly_budget_cents = 88;
    world.bots.bots.insert(manual.id.clone(), manual);
    ensure_venue_account(&mut world, manual_actor);
    let manual_fin = world
        .agent_financials(manual_actor)
        .expect("manual bot financials");
    assert_eq!(manual_fin.fees_cents, 77);
    assert_eq!(manual_fin.weekly_budget_cents, 88);

    // Legacy venue seed actor is never a bot.
    ensure_venue_account(&mut world, "bot_collector");
    let seed_fin = world
        .agent_financials("bot_collector")
        .expect("legacy venue financials");
    assert_eq!(seed_fin.fees_cents, 0);
    assert_eq!(seed_fin.weekly_budget_cents, 0);

    let profile = world
        .create_profile("Lookup Trader", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    assert!(world.agent_financials(&profile).is_some());
    assert!(world.agent_financials("unknown_a32_actor").is_none());
}

#[test]
fn fee_paid_routes_only_to_registered_bots() {
    let mut world = world_with_bots();

    // Indexed active bot.
    let bot = active_bot(&world);
    let actor = bot.actor_id.clone();
    set_vault(&mut world, &actor, 100_000);
    let before = world.bots.bots[&bot.id].fees_cents;
    post_fee_to_house(
        &mut world,
        &actor,
        Wallet::Vault,
        250,
        Some("a32-indexed".to_string()),
        "test fee",
        T0,
    )
    .expect("indexed bot fee");
    assert_eq!(world.bots.bots[&bot.id].fees_cents, before + 250);

    // Manually inserted unindexed bot.
    let manual_actor = "bot_manual_fee_a32";
    let manual = manual_bot("firm_manual_fee_a32", manual_actor, "flipper");
    let manual_id = manual.id.clone();
    world.bots.bots.insert(manual_id.clone(), manual);
    set_vault(&mut world, manual_actor, 100_000);
    post_fee_to_house(
        &mut world,
        manual_actor,
        Wallet::Vault,
        111,
        Some("a32-manual".to_string()),
        "test fee",
        T0,
    )
    .expect("manual bot fee");
    assert_eq!(world.bots.bots[&manual_id].fees_cents, 111);

    // Former bot actor no longer mutates any live bot.
    let former_bot = other_active_bot(&world, &bot.id);
    let former_actor = former_bot.actor_id.clone();
    assert!(world.retire_agent(&former_bot.id, T0 + 1_000));
    set_vault(&mut world, &former_actor, 100_000);
    let before_bots = world.bots.bots.clone();
    post_fee_to_house(
        &mut world,
        &former_actor,
        Wallet::Vault,
        222,
        Some("a32-former".to_string()),
        "test fee",
        T0,
    )
    .expect("former venue fee");
    assert_eq!(world.bots.bots, before_bots);

    // Legacy venue seed actor never mutates a live bot.
    ensure_funded_venue_seed_account(&mut world, "bot_collector", T0).expect("legacy seed account");
    let before_bots = world.bots.bots.clone();
    post_fee_to_house(
        &mut world,
        "bot_collector",
        Wallet::Vault,
        33,
        Some("a32-seed".to_string()),
        "test fee",
        T0,
    )
    .expect("legacy seed fee");
    assert_eq!(world.bots.bots, before_bots);

    // Profile fees stay on the profile and never touch bot state.
    let profile = world
        .create_profile("Fee Trader", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    fund_profile(&mut world, &profile, 100_000);
    let before_profile_fees = world.profile(&profile).expect("profile").fees_cents;
    let before_bots = world.bots.bots.clone();
    post_fee_to_house(
        &mut world,
        &profile,
        Wallet::Vault,
        50,
        Some("a32-profile".to_string()),
        "test fee",
        T0,
    )
    .expect("profile fee");
    assert_eq!(
        world.profile(&profile).expect("profile").fees_cents,
        before_profile_fees + 50
    );
    assert_eq!(world.bots.bots, before_bots);
}

#[test]
fn refresh_accounting_if_bot_updates_indexed_and_manual_bots_only() {
    let mut world = world_with_bots();

    // Indexed active bot refreshes stored accounting on wallet credit.
    let bot = active_bot(&world);
    let actor = bot.actor_id.clone();
    ensure_venue_account(&mut world, &actor);
    let before = world.bots.bots[&bot.id].last_net_worth_cents;
    world.credit_venue_wallet(
        &actor,
        Wallet::Vault,
        500_000,
        LedgerKind::Other,
        None,
        "test credit",
        T0,
    );
    let fin = world.agent_financials(&actor).expect("bot financials");
    let stored = &world.bots.bots[&bot.id];
    assert_eq!(stored.last_net_worth_cents, fin.net_worth_cents);
    assert_eq!(stored.last_net_worth_cents, before + 500_000);

    // Manually inserted unindexed bot is found through the fallback scan.
    let manual_actor = "bot_manual_refresh_a32";
    world.bots.bots.insert(
        "firm_manual_refresh_a32".to_string(),
        manual_bot("firm_manual_refresh_a32", manual_actor, "flipper"),
    );
    ensure_funded_venue_seed_account(&mut world, manual_actor, T0)
        .expect("manual bot venue funding");
    let manual_fin = world
        .agent_financials(manual_actor)
        .expect("manual bot financials");
    assert_eq!(
        world.bots.bots["firm_manual_refresh_a32"].last_net_worth_cents,
        manual_fin.net_worth_cents
    );

    // Former bot, plain venue account and legacy seed never refresh bot state.
    let former_bot = other_active_bot(&world, &bot.id);
    let former_actor = former_bot.actor_id.clone();
    assert!(world.retire_agent(&former_bot.id, T0 + 1_000));
    set_vault(&mut world, &former_actor, 10_000);
    set_vault(&mut world, "bot_plain_venue_a32", 10_000);
    let before_bots = world.bots.bots.clone();
    world.credit_venue_wallet(
        &former_actor,
        Wallet::Vault,
        1_000,
        LedgerKind::Other,
        None,
        "test credit",
        T0,
    );
    world.credit_venue_wallet(
        "bot_plain_venue_a32",
        Wallet::Vault,
        1_000,
        LedgerKind::Other,
        None,
        "test credit",
        T0,
    );
    ensure_funded_venue_seed_account(&mut world, "bot_collector", T0).expect("legacy seed account");
    world.credit_venue_wallet(
        "bot_collector",
        Wallet::Vault,
        1_000,
        LedgerKind::Other,
        None,
        "test credit",
        T0,
    );
    assert_eq!(world.bots.bots, before_bots);
}

#[test]
fn actor_exists_uses_profile_venue_and_bot_paths() {
    let mut world = world_with_bots();
    world.rules.simulation.agent_business.enabled = true;
    let shares = |holder: &str| {
        vec![OwnershipShare {
            holder_id: holder.to_string(),
            share_bps: 1_000,
        }]
    };
    let external = shares("investor:a32");

    // Indexed bot resolves through the bots lookup even without a venue account.
    let bot = active_bot(&world);
    let actor = bot.actor_id.clone();
    world.venue_accounts.accounts.remove(&actor);
    world.market.actor_cash.remove(&actor);
    world
        .set_agent_ownership(&actor, &external, T0)
        .expect("indexed bot actor exists");

    // Manually inserted unindexed bot resolves through the fallback scan.
    let manual_actor = "bot_manual_exists_a32";
    world.bots.bots.insert(
        "firm_manual_exists_a32".to_string(),
        manual_bot("firm_manual_exists_a32", manual_actor, "flipper"),
    );
    world
        .set_agent_ownership(manual_actor, &external, T0)
        .expect("manual bot actor exists");

    // Profile and venue account paths remain accepted.
    let profile = world
        .create_profile("Exists Trader", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world
        .set_agent_ownership(&profile, &external, T0)
        .expect("profile exists");
    ensure_venue_account(&mut world, "bot_plain_venue_a32");
    world
        .set_agent_ownership("bot_plain_venue_a32", &external, T0)
        .expect("venue account exists");
    ensure_funded_venue_seed_account(&mut world, "bot_collector", T0).expect("legacy seed account");
    world
        .set_agent_ownership("bot_collector", &external, T0)
        .expect("legacy seed exists as venue account");

    // Former bot without a venue account is not a live bot.
    let former_bot = other_active_bot(&world, &bot.id);
    let former_actor = former_bot.actor_id.clone();
    assert!(world.retire_agent(&former_bot.id, T0 + 1_000));
    world.venue_accounts.accounts.remove(&former_actor);
    world.market.actor_cash.remove(&former_actor);
    let err = world
        .set_agent_ownership(&former_actor, &external, T0)
        .expect_err("former bot actor is not an existing actor");
    assert!(matches!(err, WorldError::ProfileNotFound));

    let err = world
        .set_agent_ownership("unknown_a32_actor", &external, T0)
        .expect_err("unknown actor rejected");
    assert!(matches!(err, WorldError::ProfileNotFound));
}

#[test]
fn external_inflow_tracking_updates_indexed_and_manual_bots_only() {
    let mut world = world_with_bots();

    let bot = active_bot(&world);
    let actor = bot.actor_id.clone();
    ensure_venue_account(&mut world, &actor);
    let before = world.bots.bots[&bot.id].external_inflow_cents;
    fund_external_contribution(
        &mut world,
        &actor,
        Wallet::Vault,
        25_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "a32 bot funding",
        T0,
    )
    .expect("fund indexed bot");
    assert_eq!(
        world.bots.bots[&bot.id].external_inflow_cents,
        before + 25_000
    );

    // Manually inserted unindexed bot receives tracked external inflow.
    let manual_actor = "bot_manual_inflow_a32";
    world.bots.bots.insert(
        "firm_manual_inflow_a32".to_string(),
        manual_bot("firm_manual_inflow_a32", manual_actor, "flipper"),
    );
    ensure_funded_venue_seed_account(&mut world, manual_actor, T0).expect("fund manual bot venue");
    assert_eq!(
        world.bots.bots["firm_manual_inflow_a32"].external_inflow_cents,
        2_000_000
    );

    // Legacy seed actor funding never mutates a live bot.
    let before_bots = world.bots.bots.clone();
    ensure_funded_venue_seed_account(&mut world, "bot_collector", T0).expect("fund legacy seed");
    assert_eq!(world.bots.bots, before_bots);
}

#[test]
fn interbank_offer_eligibility_uses_bot_lookup_without_venue_account() {
    let mut world = world_with_bots();
    enable_interbank(&mut world);

    // Indexed active bot without a venue account still passes eligibility; it
    // fails later on the missing balance, not ProfileNotFound.
    let bot = active_bot(&world);
    let actor = bot.actor_id.clone();
    world.venue_accounts.accounts.remove(&actor);
    world.market.actor_cash.remove(&actor);
    let err = world
        .open_interbank_offer(&actor, &interbank_request(), T0)
        .expect_err("no venue balance");
    assert!(
        matches!(err, WorldError::InsufficientFunds { .. }),
        "indexed bot must pass eligibility via bot lookup, got {err:?}"
    );

    // Manually inserted unindexed bot passes eligibility through fallback scan.
    let manual_actor = "bot_manual_lender_a32";
    world.bots.bots.insert(
        "firm_manual_lender_a32".to_string(),
        manual_bot("firm_manual_lender_a32", manual_actor, "flipper"),
    );
    let err = world
        .open_interbank_offer(manual_actor, &interbank_request(), T0)
        .expect_err("no venue balance");
    assert!(
        matches!(err, WorldError::InsufficientFunds { .. }),
        "manual bot must pass eligibility via fallback, got {err:?}"
    );

    // Profile with funds opens successfully.
    let profile = world
        .create_profile("Interbank Lender", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    fund_profile(&mut world, &profile, 100_000);
    world
        .open_interbank_offer(&profile, &interbank_request(), T0)
        .expect("profile lender eligible");

    // Venue account and legacy seed actor still pass via venue account path.
    set_vault(&mut world, "bot_plain_venue_a32", 100_000);
    world
        .open_interbank_offer("bot_plain_venue_a32", &interbank_request(), T0)
        .expect("venue account lender eligible");
    ensure_funded_venue_seed_account(&mut world, "bot_collector", T0).expect("legacy seed account");
    world
        .open_interbank_offer("bot_collector", &interbank_request(), T0)
        .expect("legacy seed venue account eligible");

    let err = world
        .open_interbank_offer("unknown_a32_actor", &interbank_request(), T0)
        .expect_err("unknown actor rejected");
    assert!(matches!(err, WorldError::ProfileNotFound));

    // Former bot actor is rejected by the inactive-actor guard.
    let former_bot = other_active_bot(&world, &bot.id);
    let former_actor = former_bot.actor_id.clone();
    assert!(world.retire_agent(&former_bot.id, T0 + 1_000));
    set_vault(&mut world, &former_actor, 100_000);
    let err = world
        .open_interbank_offer(&former_actor, &interbank_request(), T0)
        .expect_err("former bot rejected");
    assert!(matches!(err, WorldError::ProfileRetired));
}

#[test]
fn insurance_policyholder_validation_uses_bot_lookup_without_venue_account() {
    let mut world = world_with_bots();
    enable_insurance(&mut world);
    let missing_loan = |reference_id: &str| InsurancePolicyRequest {
        reference_kind: "interbank".to_string(),
        reference_id: reference_id.to_string(),
        coverage_cents: 10_000,
        term_days: None,
    };

    // Indexed active bot without a venue account passes policyholder
    // validation and reaches the missing reference loan check.
    let bot = active_bot(&world);
    let actor = bot.actor_id.clone();
    world.venue_accounts.accounts.remove(&actor);
    world.market.actor_cash.remove(&actor);
    let err = world
        .open_insurance_policy(&actor, &missing_loan("missing_a32"), T0)
        .expect_err("missing loan");
    assert!(
        matches!(err, WorldError::InsuranceRuleViolation(_)),
        "indexed bot must pass policyholder lookup, got {err:?}"
    );

    // Manually inserted unindexed bot passes validation via fallback scan.
    let manual_actor = "bot_manual_insured_a32";
    world.bots.bots.insert(
        "firm_manual_insured_a32".to_string(),
        manual_bot("firm_manual_insured_a32", manual_actor, "flipper"),
    );
    let err = world
        .open_insurance_policy(manual_actor, &missing_loan("missing_a32"), T0)
        .expect_err("missing loan");
    assert!(
        matches!(err, WorldError::InsuranceRuleViolation(_)),
        "manual bot must pass policyholder lookup, got {err:?}"
    );

    // Profile with an active loan opens a policy; venue/seed paths are valid.
    let profile = world
        .create_profile("Insured Trader", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    fund_profile(&mut world, &profile, 100_000);
    insert_active_loan(&mut world, "ib_loan_profile_a32", &profile, "lender");
    world
        .open_insurance_policy(&profile, &missing_loan("ib_loan_profile_a32"), T0)
        .expect("profile policy");

    set_vault(&mut world, "bot_plain_venue_a32", 100_000);
    insert_active_loan(
        &mut world,
        "ib_loan_venue_a32",
        "bot_plain_venue_a32",
        "lender",
    );
    world
        .open_insurance_policy(
            "bot_plain_venue_a32",
            &missing_loan("ib_loan_venue_a32"),
            T0,
        )
        .expect("venue policy");

    ensure_funded_venue_seed_account(&mut world, "bot_collector", T0).expect("legacy seed account");
    insert_active_loan(&mut world, "ib_loan_seed_a32", "bot_collector", "lender");
    world
        .open_insurance_policy("bot_collector", &missing_loan("ib_loan_seed_a32"), T0)
        .expect("legacy seed venue policy");

    // Indexed bot with funds can open a real policy.
    set_vault(&mut world, &actor, 100_000);
    insert_active_loan(&mut world, "ib_loan_bot_a32", &actor, "lender");
    world
        .open_insurance_policy(&actor, &missing_loan("ib_loan_bot_a32"), T0)
        .expect("indexed bot policy");

    let err = world
        .open_insurance_policy("unknown_a32_actor", &missing_loan("missing_a32"), T0)
        .expect_err("unknown policyholder rejected");
    assert!(matches!(err, WorldError::ProfileNotFound));

    let former_bot = other_active_bot(&world, &bot.id);
    let former_actor = former_bot.actor_id.clone();
    assert!(world.retire_agent(&former_bot.id, T0 + 1_000));
    set_vault(&mut world, &former_actor, 100_000);
    let err = world
        .open_insurance_policy(&former_actor, &missing_loan("missing_a32"), T0)
        .expect_err("former policyholder rejected");
    assert!(matches!(err, WorldError::ProfileRetired));
}

#[test]
fn plan_auction_bid_recognizes_manual_unindexed_bot_archetype() {
    let mut world = world_with_bots();
    world.rules.simulation.realism.enabled = true;
    world.rules.simulation.realism.auction_strategy_enabled = true;

    let seller = active_bot(&world);
    let unique_sku = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| {
            !meta.stackable && meta.seed_price_cents > 0 && world.is_sku_tradable(sku)
        })
        .max_by_key(|(_, meta)| meta.seed_price_cents)
        .map(|(sku, _)| sku.clone())
        .expect("unique sku");
    let instance_id = world
        .mint_instance(
            &seller.actor_id,
            &unique_sku,
            100_000,
            None,
            None,
            1_000,
            "test_seed",
            None,
            None,
        )
        .expect("minted instance");
    let lot = world
        .create_auction_lot(
            &seller.actor_id,
            &engine::lots::CreateAuctionRequest {
                title: "A32 sniper lot".to_string(),
                description: "Auction lookup test lot".to_string(),
                instances: vec![instance_id],
                stacks: Vec::new(),
                start_price_cents: 2_000,
                reserve_price_cents: None,
                buy_now_cents: Some(50_000),
                duration_ms: 21_600_000,
            },
            T0,
        )
        .expect("auction lot");
    let fvm: i64 = lot
        .items
        .iter()
        .map(|item| {
            let unit = world.venue_unit_fvm_cents(&item.sku, item.instance_id.as_deref());
            if item.kind == "instance" {
                unit
            } else {
                unit.saturating_mul(i64::try_from(item.qty).unwrap_or(i64::MAX))
            }
        })
        .fold(0i64, i64::saturating_add)
        .max(1);

    // Manually inserted sniper bot resolves through fallback; its 10_000 max
    // multiple and aggressive zero-shade produce a bid equal to the lot FVM.
    let manual_actor = "bot_manual_sniper_a32";
    world.bots.bots.insert(
        "firm_manual_sniper_a32".to_string(),
        manual_bot("firm_manual_sniper_a32", manual_actor, "sniper"),
    );
    set_vault(&mut world, manual_actor, 100_000_000);
    let snipe_at = lot.end_at_ms - 100_000;
    let plan = world
        .plan_auction_bid(manual_actor, &lot.id, snipe_at)
        .expect("sniper plan");
    assert!(fvm > plan.min_bid_cents);
    assert_eq!(plan.bid_cents, fvm);
    assert_eq!(plan.shade_bps, 0);

    // Former bot actor keeps the profile fallback (not the bot archetype).
    let former_bot = other_active_bot(&world, &seller.id);
    let former_actor = former_bot.actor_id.clone();
    assert!(world.retire_agent(&former_bot.id, T0 + 1_000));
    set_vault(&mut world, &former_actor, 100_000_000);
    let former_plan = world
        .plan_auction_bid(&former_actor, &lot.id, snipe_at)
        .expect("former plan as profile");
    assert!(former_plan.bid_cents < fvm);
}
