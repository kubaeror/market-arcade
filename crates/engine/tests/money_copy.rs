//! Player-facing engine copy uses USD (`$`) and catalog display names instead
//! of raw integer cents or raw SKU identifiers.

#![allow(clippy::too_many_lines)]

mod common;

use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use domain::games::{GamesArtifact, parse_games_artifact};
use domain::pricebook::{PriceBook, parse_pricebook};
use engine::WorldError;
use engine::auto_buy::AutoBuyRuleRequest;
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest, CreditRepayRequest};
use engine::exchange::{ShopGiveStackLine, ShopReceiveLine, ShopTradeRequest};
use engine::games::{
    GameResultItemKind, GameResultItemRef, GameResultSellRequest, OpenGameCasesRequest,
};
use engine::items::ContainerOpenRequest;
use engine::market::requests::OrderRequest;
use engine::progression::quests::rewards;
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR,
    IntakeState, sku_quote,
};
use engine::venues::StackLine;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const TICK: i64 = 300_000;
const STICKER: &str = "sticker-34_stack";
const HIGH_STICKER: &str = "sticker-103_stack";
const KEY: &str = "key-1385_stack";
const CASE: &str = "crate-4669_stack";

fn assert_usd_copy(text: &str, context: &str) {
    assert!(text.contains('$'), "{context} should format USD: {text}");
    assert!(
        !text.to_ascii_lowercase().contains("cents"),
        "{context} still mentions cents: {text}"
    );
}

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    world.bots.initialized = true;
    world.bots.bots.clear();
    let id = world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world
        .profile_mut(&id)
        .expect("profile")
        .balances
        .vault_cents = 1_000_000;
    world
        .profile_mut(&id)
        .expect("profile")
        .balances
        .market_cents = 1_000_000;
    (world, id)
}

fn latest_notification(world: &World, profile: &str, kind: &str) -> String {
    world
        .profile(profile)
        .expect("profile")
        .notifications
        .iter()
        .rev()
        .find(|note| note.kind == kind)
        .unwrap_or_else(|| panic!("notification {kind}"))
        .message
        .clone()
}

fn latest_journal(world: &World, profile: &str, kind: &str) -> String {
    world
        .profile(profile)
        .expect("profile")
        .journal
        .iter()
        .rev()
        .find(|entry| entry.kind == kind)
        .unwrap_or_else(|| panic!("journal {kind}"))
        .text
        .clone()
}

#[test]
fn error_display_variants_format_usd_and_hide_raw_skus() {
    let funds = WorldError::InsufficientFunds {
        required_cents: 1500,
        available_cents: 400,
    }
    .to_string();
    assert_eq!(
        funds,
        "insufficient funds: $15.00 required, $4.00 available"
    );

    let shop = WorldError::InsufficientShopValue {
        give_value_cents: 120_000,
        receive_value_cents: 100_000,
    }
    .to_string();
    assert_eq!(
        shop,
        "give-side value $1,200.00 exceeds receive-side value $1,000.00"
    );

    let lot = WorldError::LotBidTooLow { minimum_cents: 250 }.to_string();
    assert_eq!(lot, "bid too low: minimum is $2.50");

    let budget = WorldError::HouseCreditBudgetExceeded {
        requested_cents: 100_000,
        available_cents: 5_000,
    }
    .to_string();
    assert_eq!(
        budget,
        "house credit budget exceeded: requested $1,000.00, available $50.00"
    );

    let items = WorldError::InsufficientItems {
        sku: STICKER.to_string(),
        requested: 2,
        available: 1,
    }
    .to_string();
    assert_eq!(items, "insufficient items: 2 requested, 1 available");
    assert!(!items.contains(STICKER));
}

#[test]
fn error_display_variants_hide_raw_skus_and_instance_ids() {
    let cases = [
        (
            WorldError::ItemNotTradable {
                sku: STICKER.to_string(),
            },
            "item is not tradable",
        ),
        (
            WorldError::ItemLocked {
                item_id: "inst_000000000001".to_string(),
                unlock_at_ms: 1_700_000_000_000,
                lock_scope: domain::enums::LockScope::Both,
            },
            "item is locked until",
        ),
        (
            WorldError::VaultIntakeFull {
                sku: STICKER.to_string(),
            },
            "VAULT730 is not buying this item right now",
        ),
        (
            WorldError::VaultBuybackSuspended {
                sku: STICKER.to_string(),
            },
            "VAULT730 buyback for this item is temporarily suspended",
        ),
        (
            WorldError::VaultOutOfStock {
                sku: STICKER.to_string(),
                requested: 2,
                available: 1,
            },
            "VAULT730 stock is insufficient: 2 requested, 1 available",
        ),
        (
            WorldError::MissingKeys {
                container_sku: CASE.to_string(),
                key_sku: KEY.to_string(),
                required: 1,
                available: 0,
            },
            "not enough keys for container: need 1, have 0",
        ),
        (
            WorldError::ProvenanceIneligible {
                sku: STICKER.to_string(),
            },
            "item is not provenance eligible",
        ),
        (
            WorldError::ContactLocked {
                contact: "mira".to_string(),
            },
            "contact is locked",
        ),
        (
            WorldError::TrustTooLow {
                contact: "architect".to_string(),
                required: 4,
                current: 2,
            },
            "contact trust level 2 is below required level 4",
        ),
        (
            WorldError::AlreadyCertified {
                instance_id: "inst_000000000001".to_string(),
            },
            "item is already certified",
        ),
        (
            WorldError::CollateralLocked {
                item_id: STICKER.to_string(),
            },
            "item is locked as credit collateral",
        ),
        (
            WorldError::OfficeItemLocked {
                item_id: "furniture_alpha".to_string(),
            },
            "office item is locked",
        ),
        (
            WorldError::OfficeItemNotOwned {
                item_id: "inst_000000000001".to_string(),
            },
            "office display item is not owned",
        ),
    ];
    for (error, expected) in cases {
        let text = error.to_string();
        assert!(text.contains(expected), "unexpected error copy: {text}");
        assert!(!text.contains(STICKER), "raw SKU leaked: {text}");
        assert!(!text.contains(CASE), "raw container SKU leaked: {text}");
        assert!(!text.contains(KEY), "raw key SKU leaked: {text}");
        assert!(!text.contains("inst_"), "raw instance id leaked: {text}");
        assert!(!text.contains("mira"), "raw contact id leaked: {text}");
        assert!(!text.contains("architect"), "raw contact id leaked: {text}");
        assert!(
            !text.contains("furniture_alpha"),
            "raw office item id leaked: {text}"
        );
    }
}

#[test]
fn vault_checkout_buyback_and_conflict_copy_use_usd_and_catalog_names() {
    let (mut world, alice) = setup("Vault Copy");
    let quote = sku_quote(&world, STICKER, Some(&alice)).expect("quote");
    let valid = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: None,
        accept_changed: false,
    };
    let preview = world.preview_checkout(&alice, &valid).expect("preview");
    let stale = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            expected_unit_price_cents: Some(quote.sale_cents - 1),
            ..valid.items[0].clone()
        }],
        expected_total_cents: Some(preview.total_cents - 7),
        accept_changed: false,
    };
    let stale_preview = world
        .preview_checkout(&alice, &stale)
        .expect("stale preview");
    assert_eq!(stale_preview.changed_lines.len(), 2);
    for change in &stale_preview.changed_lines {
        assert_usd_copy(&change.message, "checkout change message");
        assert!(!change.message.contains(STICKER), "{}", change.message);
    }
    let price_change = stale_preview
        .changed_lines
        .iter()
        .find(|change| change.reason == "price_changed")
        .expect("price change");
    assert_eq!(
        price_change.display_name.as_deref(),
        Some("Sticker | Banana")
    );
    assert!(price_change.message.contains("Sticker | Banana"));

    let execute = CheckoutRequest {
        expected_total_cents: Some(preview.total_cents),
        ..valid
    };
    world
        .execute_checkout(&alice, &execute, T0)
        .expect("checkout");
    let note = latest_notification(&world, &alice, "vault_purchase");
    let journal = latest_journal(&world, &alice, "vault_purchase");
    assert_usd_copy(&note, "checkout notification");
    assert_usd_copy(&journal, "checkout journal");

    // Fresh world for buyback copy.
    let (mut world, alice) = setup("Buyback Copy");
    world
        .mint_stack(&alice, STICKER, 2, 200, "test", None, None)
        .expect("stack");
    world.vault.stock_units.insert(STICKER.to_string(), 0);
    if let Some(state) = world.vault.skus.get_mut(STICKER) {
        state.intake_state = IntakeState::Open;
        state.state_since_ms = world.world_time_ms;
    }
    let category = world
        .catalog
        .sku(STICKER)
        .map_or_else(String::new, |meta| meta.category.clone());
    let _ = world.refresh_vault_category_state(&category);
    world.vault.house.treasury.reserve_cents = world.vault.house.treasury.target_cents;
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let preview = world
        .preview_buyback(&alice, &request)
        .expect("buyback preview");
    assert!(preview.total_cents > 0);
    world
        .execute_buyback(&alice, &request, T0)
        .expect("buyback execute");
    let note = latest_notification(&world, &alice, "vault_buyback");
    let journal = latest_journal(&world, &alice, "vault_buyback");
    assert_usd_copy(&note, "buyback notification");
    assert_usd_copy(&journal, "buyback journal");
}

#[test]
fn shop_trade_copy_uses_usd_and_catalog_names() {
    let (mut world, alice) = setup("Shop Copy");
    world.rules.booms.enabled = false;
    world.world_events.boom_bootstrapped = true;
    world.world_events.active_booms.clear();
    world.world_events.content.promo_campaigns.clear();
    world.world_events.content.boom_events.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.vault.next_promo_serial = 1;
    let ensure_house_stack = |world: &mut World, sku: &str, qty: u64| {
        let price = world
            .catalog
            .sku(sku)
            .map_or(100, |meta| meta.seed_price_cents);
        world
            .mint_stack(
                HOUSE_RETAIL_ACTOR,
                sku,
                qty,
                price * i64::try_from(qty).unwrap_or(1),
                "vault_initial",
                None,
                None,
            )
            .expect("house stack");
        world.vault_adjust_stock(sku, i64::try_from(qty).unwrap_or(1));
    };
    ensure_house_stack(&mut world, HIGH_STICKER, 5);
    world
        .mint_stack(&alice, STICKER, 2, 200, "test", None, None)
        .expect("give stack");
    let request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 2,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(HIGH_STICKER.to_string()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = world.preview_shop_trade(&alice, &request).expect("preview");
    assert!(preview.valid && preview.can_execute, "{:?}", preview.issues);
    let mut stale = request.clone();
    stale.receive_items[0].expected_unit_price_cents =
        Some(preview.receive_lines[0].unit_price_cents - 1);
    stale.expected_receive_value_cents = Some(preview.receive_value_cents - 5);
    stale.expected_topup_cents = Some(preview.required_topup_cents - 3);
    stale.expected_give_value_cents = Some(preview.give_value_cents - 2);
    let stale_preview = world
        .preview_shop_trade(&alice, &stale)
        .expect("stale preview");
    assert!(!stale_preview.can_execute);
    for line in &stale_preview.changed_lines {
        assert_usd_copy(&line.message, "shop change message");
        assert!(!line.message.contains(STICKER));
        assert!(!line.message.contains(HIGH_STICKER));
    }
    let price_line = stale_preview
        .changed_lines
        .iter()
        .find(|line| line.reason == "price_changed")
        .expect("price changed");
    let high_name = world
        .catalog
        .display_name_for_sku(HIGH_STICKER)
        .expect("catalog name");
    assert_eq!(price_line.display_name.as_deref(), Some(high_name.as_str()));
    assert!(price_line.message.contains(&high_name));
    let conflict = stale_preview
        .issues
        .iter()
        .find(|issue| issue.code == "shop_trade_conflict")
        .expect("conflict issue");
    assert_usd_copy(&conflict.message, "shop conflict issue");
    assert!(!conflict.message.contains(STICKER));
    assert!(!conflict.message.contains(HIGH_STICKER));

    world
        .execute_shop_trade(&alice, &request, T0)
        .expect("execute");
    let note = latest_notification(&world, &alice, "vault_shop_trade");
    let journal = latest_journal(&world, &alice, "vault_shop_trade");
    assert_usd_copy(&note, "shop trade notification");
    assert_usd_copy(&journal, "shop trade journal");
}

#[test]
fn market_and_auto_buy_copy_use_usd_and_catalog_names() {
    let (mut world, seller) = setup("Market Seller");
    let buyer = world
        .create_profile("Market Buyer", Difficulty::Standard, None, T0)
        .expect("buyer")
        .id;
    let ask_price = 100_i64;
    world
        .mint_stack(&seller, STICKER, 2, 0, "test", None, None)
        .expect("seller stack");
    world
        .place_order(
            &seller,
            &OrderRequest {
                kind: "limit".into(),
                side: "sell".into(),
                sku: STICKER.into(),
                price_cents: Some(ask_price),
                qty: 2,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("ask");
    let rule = world
        .create_auto_buy_rule(
            &buyer,
            &AutoBuyRuleRequest {
                label: "Sniper".into(),
                enabled: true,
                sku: Some(STICKER.into()),
                max_unit_price_cents: 200,
                budget_cents: 10_000,
                total_qty: 1,
                max_qty_per_fill: 1,
                ..AutoBuyRuleRequest::default()
            },
        )
        .expect("rule");
    assert_eq!(rule.status, "active");
    world.advance_ticks(1);
    let note = latest_notification(&world, &buyer, "auto_buy_fill");
    let journal = latest_journal(&world, &buyer, "auto_buy_fill");
    assert_usd_copy(&note, "auto-buy notification");
    assert_usd_copy(&journal, "auto-buy journal");
    assert!(note.contains("Sticker | Banana"));
    assert!(journal.contains("Sticker | Banana"));
    assert!(!note.contains(STICKER));
    assert!(!journal.contains(STICKER));
    // Market fill notifications/journals carry USD and catalog names too.
    let buyer_note = latest_notification(&world, &buyer, "market_fill");
    assert_usd_copy(&buyer_note, "market fill notification");
    assert!(buyer_note.contains("Sticker | Banana"));
    assert!(!buyer_note.contains(STICKER));
}

#[test]
fn watchlist_and_container_copy_use_usd_and_catalog_names() {
    let (mut world, alice) = setup("Watch Copy");
    let quote = world.quote(STICKER, None).expect("quote");
    let price_now = quote
        .mid_cents
        .or(quote.last_price_cents)
        .unwrap_or(quote.fvm_cents)
        .max(1);
    world
        .set_price_alert(&alice, STICKER, Some(1), None)
        .expect("alert");
    // Seed a stale baseline so the price-move alert also fires.
    world
        .profile_mut(&alice)
        .expect("profile")
        .watchlist_last_price_cents
        .insert(STICKER.to_string(), price_now.saturating_mul(2));
    let tick_end = (world.world_time_ms / TICK + 1) * TICK;
    world.on_sim_watchlist_tick(tick_end);
    let profile = world.profile(&alice).expect("profile");
    let notes: Vec<&str> = profile
        .notifications
        .iter()
        .filter(|note| {
            note.kind == "watchlist_target_alert" || note.kind == "watchlist_price_alert"
        })
        .map(|note| note.message.as_str())
        .collect();
    assert!(!notes.is_empty(), "watchlist alerts fired");
    for message in &notes {
        assert_usd_copy(message, "watchlist alert");
        assert!(!message.contains(STICKER), "{message}");
        assert!(message.contains("Sticker | Banana"), "{message}");
    }

    let (mut world, alice) = setup("Container Copy");
    world
        .mint_stack(&alice, "crate-4669_stack", 1, 500, "test", None, None)
        .expect("crates");
    world
        .mint_stack(&alice, KEY, 1, 300, "test", None, None)
        .expect("keys");
    let result = world
        .open_containers(
            &alice,
            &ContainerOpenRequest {
                sku: "crate-4669_stack".to_string(),
                qty: Some(1),
                all_possible: None,
            },
            T0,
        )
        .expect("open");
    assert_eq!(result.opened_qty, 1);
    let note = latest_notification(&world, &alice, "container_open");
    let journal = latest_journal(&world, &alice, "container_open");
    assert_usd_copy(&note, "container notification");
    assert!(!journal.to_ascii_lowercase().contains("cents"), "{journal}");
    assert!(journal.contains("CS20 Case"), "{journal}");
    assert!(!note.contains("crate-4669"));
    assert!(!journal.contains("crate-4669"));
}

#[test]
fn credit_and_quest_reward_copy_use_usd() {
    let (mut world, actor) = setup("Credit Copy");
    let unique = {
        let mut list: Vec<(i64, String)> = world
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 2_000)
            .map(|(sku, meta)| (meta.seed_price_cents, sku.clone()))
            .collect();
        list.sort();
        list[0].1.clone()
    };
    let stack_sku = {
        let mut list: Vec<(i64, String)> = world
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| meta.stackable && meta.seed_price_cents >= 500)
            .map(|(sku, meta)| (meta.seed_price_cents, sku.clone()))
            .collect();
        list.sort();
        list[0].1.clone()
    };
    let instance = world
        .mint_instance(
            &actor, &unique, 100_000, None, None, 10_000, "test", None, None,
        )
        .expect("instance");
    world
        .mint_stack(&actor, &stack_sku, 10, 20_000, "test", None, None)
        .expect("stack");
    world
        .add_credit_collateral(
            &actor,
            &CreditCollateralRequest {
                instance_ids: vec![instance],
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 10,
                }],
            },
            T0,
        )
        .expect("collateral");
    let summary = world.credit_summary(&actor);
    let principal = summary.credit_limit_cents / 4;
    assert!(principal > 0);
    world
        .borrow_credit(
            &actor,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            T0,
        )
        .expect("borrow");
    let borrow_note = latest_notification(&world, &actor, "credit_borrowed");
    let borrow_journal = latest_journal(&world, &actor, "credit_borrow");
    assert_usd_copy(&borrow_note, "borrow notification");
    assert_usd_copy(&borrow_journal, "borrow journal");
    world
        .repay_credit(
            &actor,
            &CreditRepayRequest {
                amount_cents: Some(principal / 2),
            },
            T0 + 1_000,
        )
        .expect("repay");
    let repay_note = latest_notification(&world, &actor, "credit_repay");
    assert_usd_copy(&repay_note, "repay notification");
    // Crash collateral hard to force immediate liquidation and history notes.
    world.market.ensure_state(&unique).expect("state");
    world.market.ensure_state(&stack_sku).expect("state");
    let debt = world.credit_summary(&actor).loan.expect("loan").debt_cents;
    let collateral = world.credit_account_collateral_values(&actor).0;
    let factor =
        engine::valuation::mul_div_sat(debt * 10_000 / 9_000, 10_000, collateral).clamp(1, 9_999);
    for sku in [&unique, &stack_sku] {
        if let Some(state) = world.market.skus.get_mut(sku) {
            let new_ref =
                engine::valuation::mul_div_sat(state.reference_price_cents, factor, 10_000).max(1);
            state.reference_price_cents = new_ref;
            state.reference_anchor_cents = new_ref;
            let new_fvm = engine::valuation::mul_div_sat(state.fvm_cents, factor, 10_000).max(1);
            state.fvm_cents = new_fvm;
            state.fvm_tick_start_cents = new_fvm;
        }
    }
    world.on_credit_tick(T0 + 300_000);
    assert!(world.credit_summary(&actor).loan.is_none());
    let liquidation_note = latest_notification(&world, &actor, "margin_liquidation");
    assert_usd_copy(&liquidation_note, "liquidation notification");
    let history = world.credit_history(&actor);
    let liquidation = history
        .iter()
        .find(|entry| entry.kind == "liquidation")
        .expect("liquidation history");
    assert_usd_copy(&liquidation.note, "liquidation history note");

    // Quest cash reward summary.
    let (mut world, quester) = setup("Quest Copy");
    let reward = domain::content::RewardDef {
        kind: "cash".to_string(),
        wallet: Some("vault".to_string()),
        amount_cents: Some(2_500),
        ..Default::default()
    };
    rewards::apply_rewards(&mut world, &quester, "copy_quest", &[reward], "quest", T0)
        .expect("rewards");
    let quest_note = latest_notification(&world, &quester, "quest_claimed");
    let quest_journal = latest_journal(&world, &quester, "quest_claimed");
    assert_usd_copy(&quest_note, "quest notification");
    assert_usd_copy(&quest_journal, "quest journal");
    assert!(quest_note.contains("$25.00"));
}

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

fn full_world_at(now_ms: i64) -> (World, String) {
    let (catalog, content, book, artifact) = full_data();
    let sha = "a".repeat(64);
    let (mut world, _) = engine::world::initialize_new_world_with_pricebook(
        catalog,
        content,
        &content.config,
        730,
        now_ms,
        Some((book, &sha)),
    )
    .expect("full world initializes");
    world
        .attach_games_catalog(artifact.clone())
        .expect("games catalog attaches");
    let profile = world
        .create_profile("Copy Tester", Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    (world, profile)
}

#[test]
fn games_and_result_error_copy_use_usd_and_catalog_names() {
    let day = 86_400_000_i64;
    let now = 10 * day;
    let (mut world, profile) = full_world_at(now);
    // Expire event-tagged availability so standard cases can open.
    world.world_events.active_booms.clear();
    for event in &mut world.world_events.events {
        if event.end_at_ms > world.world_time_ms {
            event.end_at_ms = world.world_time_ms;
        }
    }
    world.world_events.boom_history.clear();
    let case_id = "gcase_0001";
    let case_name = world
        .games_catalog
        .case(case_id)
        .expect("case")
        .name
        .clone();
    let open = world
        .open_game_cases(
            &profile,
            case_id,
            &OpenGameCasesRequest { qty: Some(1) },
            now + 100,
        )
        .expect("case open");
    assert_usd_copy(&open.message, "game case result message");
    assert!(!open.message.contains(case_id), "{}", open.message);
    assert!(open.message.contains(&case_name), "{}", open.message);
    let case_note = latest_notification(&world, &profile, "game_case_open");
    let case_journal = latest_journal(&world, &profile, "game_case_open");
    assert_usd_copy(&case_note, "game case notification");
    assert_usd_copy(&case_journal, "game case journal");
    assert!(case_note.contains(&case_name));
    assert!(case_journal.contains(&case_name));
    assert!(!case_note.contains(case_id));
    assert!(!case_journal.contains(case_id));

    // Per-item result action error copy: untradable known SKU becomes catalog
    // name, never raw SKU/cents.
    let stack_id = world
        .mint_stack_with_origin(&profile, KEY, 1, 100, "game_case", "game_case", None, None)
        .expect("key stack");
    let preview = world
        .sell_game_results_preview(
            &profile,
            &GameResultSellRequest {
                items: vec![GameResultItemRef {
                    kind: GameResultItemKind::Stack,
                    item_id: stack_id,
                    qty: None,
                }],
                threshold_cents: Some(1_000_000),
            },
        )
        .expect("preview");
    let error = preview.lines[0].error.as_ref().expect("line error");
    let key_name = world
        .catalog
        .display_name_for_sku(KEY)
        .expect("key display name");
    assert_eq!(error.code, "item_not_tradable");
    assert_eq!(error.display_name.as_deref(), Some(key_name.as_str()));
    assert!(error.message.contains(&key_name), "{}", error.message);
    assert!(!error.message.contains(KEY), "{}", error.message);
    assert!(!error.message.to_ascii_lowercase().contains("cents"));
}
