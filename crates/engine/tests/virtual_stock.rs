//! Large-catalog virtual/lazy VAULT730 stock tests.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeSet;
use std::time::Instant;

use domain::catalog::{Catalog, parse_catalog};
use domain::enums::{Difficulty, LockKind};
use domain::pricebook::{
    APP_ID, Availability, CURRENCY, GAME, PRICE_UNIT, PRICEBOOK_VERSION, PriceBook,
    PriceBookCoverage, PriceBookEntry, PriceBookSource, SCHEMA_VERSION, SKINPORT_API_BASE,
    SKINPORT_HISTORY_URL, SKINPORT_ITEMS_URL, SourceEndpoint,
};
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR,
    IntakeState, SupplyTier, VIRTUAL_STOCK_SKU_THRESHOLD, instance_quote,
    parse_virtual_instance_id, sku_quote, virtual_instance_id,
};
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;

struct VirtualFixture {
    catalog: Catalog,
    content: domain::content::ContentBundle,
    world: World,
    stack_sku: String,
    unique_sku: String,
    vanilla_sku: String,
}

fn repository_data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn pb_entry_with_qty(
    name: &str,
    version: Option<&str>,
    quantity: i64,
    availability: Availability,
    median: Option<i64>,
) -> PriceBookEntry {
    PriceBookEntry {
        market_hash_name: name.to_string(),
        version: version.map(str::to_string),
        currency: CURRENCY.to_string(),
        quantity,
        availability,
        suggested_price_cents: median.map(|value| value / 2),
        min_price_cents: median.map(|value| (value - 100).max(1)),
        median_price_cents: median,
        mean_price_cents: median,
        max_price_cents: median.map(|value| value + 100),
        updated_at: "2023-11-14T22:13:20Z".to_string(),
        history: None,
    }
}

fn pb_live(name: &str, quantity: i64, median: i64) -> PriceBookEntry {
    pb_entry_with_qty(
        name,
        None,
        quantity,
        Availability::LiveListing,
        Some(median),
    )
}

fn pb_unavailable(name: &str) -> PriceBookEntry {
    pb_entry_with_qty(name, None, 0, Availability::Unavailable, None)
}

fn pb_book(mut entries: Vec<PriceBookEntry>) -> PriceBook {
    entries.sort_by(|a, b| {
        (a.market_hash_name.as_str(), a.version.as_deref())
            .cmp(&(b.market_hash_name.as_str(), b.version.as_deref()))
    });
    let coverage = PriceBookCoverage::compute(&entries);
    PriceBook {
        schema_version: SCHEMA_VERSION,
        pricebook_version: PRICEBOOK_VERSION.to_string(),
        game: GAME.to_string(),
        app_id: APP_ID,
        currency: CURRENCY.to_string(),
        price_unit: PRICE_UNIT.to_string(),
        fetched_at: "2026-12-22T00:00:00Z".to_string(),
        source: PriceBookSource {
            name: "Synthetic virtual supply-tier PriceBook".to_string(),
            base_url: SKINPORT_API_BASE.to_string(),
            items: SourceEndpoint {
                url: SKINPORT_ITEMS_URL.to_string(),
                sha256: "1".repeat(64),
                row_count: entries.len() as u64,
            },
            history: SourceEndpoint {
                url: SKINPORT_HISTORY_URL.to_string(),
                sha256: "2".repeat(64),
                row_count: 0,
            },
            snapshot_sha256: "3".repeat(64),
            attribution: "Synthetic fixture for tests.".to_string(),
            caveats: "Suggested prices are non-live references.".to_string(),
        },
        coverage,
        entries,
    }
}

fn sku_market_hash_name(catalog: &Catalog, sku: &str) -> String {
    catalog
        .skus
        .iter()
        .find(|entry| entry.id == sku)
        .and_then(|entry| entry.market_hash_name.clone())
        .unwrap_or_else(|| panic!("catalog SKU `{sku}` has a market_hash_name"))
}

fn synthetic_virtual_fixture(seed: u64) -> VirtualFixture {
    synthetic_virtual_fixture_with_caps(seed, false)
}

fn synthetic_virtual_fixture_relaxed_caps(seed: u64) -> VirtualFixture {
    synthetic_virtual_fixture_with_caps(seed, true)
}

fn synthetic_virtual_fixture_with_caps(seed: u64, relax_category_caps: bool) -> VirtualFixture {
    synthetic_virtual_fixture_with_config(seed, |content| {
        if relax_category_caps {
            for cap in content.config.vault.intake.category_caps.values_mut() {
                cap.max_units = u64::MAX / 4;
                cap.max_fvm_cents = i64::MAX / 4;
                cap.max_share_house_bps = 20_000;
            }
        }
    })
}

fn synthetic_virtual_fixture_relaxed_caps_named_cases(seed: u64) -> VirtualFixture {
    synthetic_virtual_fixture_with_catalog(
        seed,
        |content| {
            for cap in content.config.vault.intake.category_caps.values_mut() {
                cap.max_units = u64::MAX / 4;
                cap.max_fvm_cents = i64::MAX / 4;
                cap.max_share_house_bps = 20_000;
            }
        },
        |catalog| {
            let mut index = 0usize;
            for sku in &mut catalog.skus {
                if sku.category == "cases_capsules"
                    && sku.stackable
                    && sku.market_hash_name.is_none()
                {
                    sku.market_hash_name = Some(format!("Named Virtual Case {index}"));
                    index += 1;
                }
            }
        },
    )
}

fn synthetic_virtual_fixture_with_config(
    seed: u64,
    mutate_content: impl FnOnce(&mut domain::content::ContentBundle),
) -> VirtualFixture {
    synthetic_virtual_fixture_with_catalog(seed, mutate_content, |_| {})
}

fn synthetic_virtual_fixture_with_limited_containers(seed: u64) -> VirtualFixture {
    synthetic_virtual_fixture_with_catalog(
        seed,
        |_| {},
        |catalog| {
            let template = catalog
                .skus
                .iter()
                .find(|sku| sku.category == "cases_capsules" && sku.stackable)
                .cloned()
                .expect("curated case/capsule template");
            for id in ["crate-4729_stack", "crate-5124_highlight_stack"] {
                let mut sku = template.clone();
                sku.id = id.to_string();
                sku.display_name = format!("Limited test container {id}");
                catalog.skus.push(sku);
            }
        },
    )
}

fn synthetic_virtual_fixture_with_catalog(
    seed: u64,
    mutate_content: impl FnOnce(&mut domain::content::ContentBundle),
    mutate_catalog: impl FnOnce(&mut Catalog),
) -> VirtualFixture {
    let (base_catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    mutate_content(&mut content);
    let mut catalog = base_catalog;
    mutate_catalog(&mut catalog);
    let stack_template = catalog
        .skus
        .iter()
        .find(|sku| sku.id == "sticker-34_stack")
        .or_else(|| catalog.skus.iter().find(|sku| sku.stackable))
        .cloned()
        .expect("stackable template");
    let unique_template = catalog
        .skus
        .iter()
        .find(|sku| sku.id == "skin-24736fc09703_fn_normal")
        .or_else(|| {
            catalog
                .skus
                .iter()
                .filter(|sku| !sku.stackable && sku.wear.is_some())
                .min_by_key(|sku| sku.seed_price_cents)
        })
        .cloned()
        .expect("unique template");
    let stack_sku = stack_template.id.clone();
    let unique_sku = unique_template.id.clone();
    let mut vanilla = unique_template.clone();
    vanilla.id = format!("{}_virt_vanilla_variant", unique_template.id);
    vanilla.wear = None;
    vanilla.wear_name = None;
    vanilla.min_float_micro = None;
    vanilla.max_float_micro = None;
    vanilla.edition = Some("normal".to_string());
    vanilla.display_name = format!("{} (Vanilla)", vanilla.display_name);
    let vanilla_sku = vanilla.id.clone();
    catalog.skus.push(vanilla);
    let mut index = 0usize;
    while catalog.skus.len() < VIRTUAL_STOCK_SKU_THRESHOLD + 7 {
        let mut sku = if index.is_multiple_of(2) {
            stack_template.clone()
        } else {
            unique_template.clone()
        };
        sku.id = format!("{}_virt_fill_{index}", sku.id);
        catalog.skus.push(sku);
        index += 1;
    }
    let world = initialize_new_world(&catalog, &content, &content.config, seed, T0)
        .expect("virtual synthetic world initializes");
    VirtualFixture {
        catalog,
        content,
        world,
        stack_sku,
        unique_sku,
        vanilla_sku,
    }
}

fn funded_profile(world: &mut World, name: &str) -> String {
    let id = world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let current = world.profile(&id).expect("profile").balances.vault_cents;
    if 5_000_000_000 > current {
        engine::economy::fund_external_contribution(
            world,
            &id,
            domain::enums::Wallet::Vault,
            5_000_000_000 - current,
            engine::economy::ExternalFundingKind::EntrantCapital,
            Some("test_virtual_stock_funding".to_string()),
            "test virtual stock funding",
            T0,
        )
        .expect("fund test profile");
    }
    id
}

fn ready_stackable_sku(world: &World, catalog: &Catalog) -> String {
    let is_open = |sku: &&domain::catalog::Sku| {
        world.vault_effective_intake_state(&sku.id) == IntakeState::Open
            && world.vault_stock_units(&sku.id) >= 6
    };
    let with_buyback = catalog
        .skus
        .iter()
        .filter(|sku| sku.stackable)
        .filter(is_open)
        .find(|sku| {
            sku_quote(world, &sku.id, None).is_ok_and(|quote| quote.buyback_cents.is_some())
        });
    with_buyback
        .or_else(|| {
            catalog
                .skus
                .iter()
                .filter(|sku| sku.stackable)
                .find(is_open)
        })
        .map(|sku| sku.id.clone())
        .expect("open stackable SKU")
}

fn checkout_stack(
    world: &mut World,
    profile: &str,
    sku: &str,
    qty: u64,
) -> engine::vault::CheckoutResult {
    let quote = sku_quote(world, sku, Some(profile)).expect("stack quote");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.to_string()),
            qty: Some(qty),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(
            quote
                .sale_cents
                .saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
        ),
        accept_changed: false,
    };
    world
        .execute_checkout(profile, &request, world.world_time_ms)
        .expect("stack checkout")
}

#[test]
fn virtual_init_is_sparse_compact_and_exposes_virtual_stock() {
    let fixture = synthetic_virtual_fixture(730);
    let world = &fixture.world;
    assert!(world.vault_virtual_stock_enabled());
    assert!(
        world.vault.skus.len() < 64,
        "no per-SKU state at init: {} keys {:?}",
        world.vault.skus.len(),
        world.vault.skus.keys().take(10).collect::<Vec<_>>()
    );
    assert!(
        world.vault.stock_units.len() < 64,
        "no per-SKU stock map at init: {:?}",
        world.vault.stock_units.keys().take(10).collect::<Vec<_>>()
    );
    let house_instances: Vec<_> = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR)
        .map(|instance| (instance.sku.clone(), instance.source.clone()))
        .collect();
    assert!(
        house_instances.is_empty(),
        "no concrete house instances at init: {house_instances:?}"
    );
    let house_stacks: Vec<_> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == HOUSE_RETAIL_ACTOR)
        .map(|stack| (stack.sku.clone(), stack.source.clone()))
        .collect();
    assert!(
        house_stacks.is_empty(),
        "no concrete house stacks at init: {house_stacks:?}"
    );
    let stack_stock = world.vault_stock_units(&fixture.stack_sku);
    assert!(stack_stock > 0);
    let stack_quote = sku_quote(world, &fixture.stack_sku, None).expect("stack quote");
    assert_eq!(stack_quote.stock_units, stack_stock);
    assert!(stack_quote.sale_cents > 0);
    let unique_stock = world.vault_stock_units(&fixture.unique_sku);
    assert!(unique_stock > 0);
    let offers = world.vault_available_offer_instances(&fixture.unique_sku);
    assert!(!offers.is_empty());
    assert_eq!(
        u64::try_from(offers.len()).unwrap_or(0),
        unique_stock,
        "virtual offers match tracked stock"
    );
    for offer in &offers {
        assert_eq!(offer.owner_id, HOUSE_RETAIL_ACTOR);
        assert!(offer.id.starts_with(engine::vault::VIRTUAL_INSTANCE_PREFIX));
        let (sku, slot) = parse_virtual_instance_id(&offer.id).expect("virtual id parses");
        assert_eq!(sku, fixture.unique_sku);
        assert_eq!(offer.id, virtual_instance_id(&fixture.unique_sku, slot));
    }
    let vanilla_offers = world.vault_available_offer_instances(&fixture.vanilla_sku);
    assert!(!vanilla_offers.is_empty());
    assert!(
        vanilla_offers.iter().all(|offer| offer.wear.is_none()),
        "optional-wear vanilla offers keep wear None"
    );
    let value = world.to_snapshot_value().expect("snapshot value");
    assert!(
        value["vault"]["skus"]
            .as_object()
            .map_or(0, serde_json::Map::len)
            < 64
    );
    assert!(
        value["vault"]["stock_units"]
            .as_object()
            .map_or(0, serde_json::Map::len)
            < 64
    );
    let encoded = serde_json::to_vec(&value).expect("snapshot encode");
    assert!(
        encoded.len() < 8 * 1024 * 1024,
        "synthetic virtual snapshot is {} bytes",
        encoded.len()
    );
}

#[test]
fn virtual_unique_offer_checkout_mints_one_deterministic_concrete_instance() {
    let mut fixture = synthetic_virtual_fixture(731);
    let profile = funded_profile(&mut fixture.world, "Virtual Unique Buyer");
    let world = &mut fixture.world;
    let offers = world.vault_available_offer_instances(&fixture.unique_sku);
    let offers_again = world.vault_available_offer_instances(&fixture.unique_sku);
    assert_eq!(offers, offers_again, "virtual offers are deterministic");
    let offer = offers[0].clone();
    let quote = instance_quote(world, &offer, Some(&profile)).expect("instance quote");
    let stock_before = world.vault_stock_units(&fixture.unique_sku);
    let balance_before = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: false,
    };
    let preview = world.preview_checkout(&profile, &request).expect("preview");
    assert!(preview.all_available);
    assert_eq!(preview.lines[0].available, 1);
    assert_eq!(preview.total_cents, quote.sale_cents);
    let result = world
        .execute_checkout(&profile, &request, world.world_time_ms)
        .expect("checkout");
    assert_eq!(result.purchased_instances, vec![offer.id.clone()]);
    let purchased_id = result.purchased_instances[0].clone();
    assert!(purchased_id.starts_with("vinst_"));
    let instance = world.instance(&purchased_id).expect("minted instance");
    assert_eq!(instance.owner_id, profile);
    assert_eq!(instance.sku, fixture.unique_sku);
    assert_eq!(instance.float_micro, offer.float_micro);
    assert_eq!(instance.wear, offer.wear);
    assert_eq!(instance.edition, offer.edition);
    assert_eq!(instance.pattern_seed, offer.pattern_seed);
    assert_eq!(instance.pattern_tier, offer.pattern_tier);
    assert_eq!(instance.pattern_label, offer.pattern_label);
    assert_eq!(instance.cost_basis_cents, quote.sale_cents);
    assert_eq!(instance.source, "vault");
    assert_eq!(instance.origin_source, "vault_initial");
    assert_eq!(instance.unlock_at_ms, Some(result.lock_until_ms));
    assert_eq!(instance.lock_kind, Some(LockKind::Purchase));
    assert!(!instance.promo_purchase);
    assert_eq!(
        world.vault_stock_units(&fixture.unique_sku),
        stock_before - 1
    );
    assert_eq!(world.vault_concrete_house_qty(&fixture.unique_sku), 0);
    let remaining = world.vault_available_offer_instances(&fixture.unique_sku);
    assert!(remaining.iter().all(|item| item.id != offer.id));
    assert_eq!(
        u64::try_from(remaining.len()).unwrap_or(0),
        stock_before - 1
    );
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents,
        balance_before - result.total_cents
    );
    assert!(world.vault.house.treasury.sales_cents >= result.total_cents);
    // Sold virtual offer cannot be bought twice.
    assert!(
        world
            .execute_checkout(&profile, &request, world.world_time_ms)
            .is_err()
    );
}

#[test]
fn virtual_noncanonical_offer_ids_are_rejected_atomically() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(734);
    let profile = funded_profile(&mut fixture.world, "Virtual Canonical");
    let world = &mut fixture.world;
    let unique_sku = fixture.unique_sku.clone();
    let offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let (parsed_sku, parsed_slot) =
        parse_virtual_instance_id(&offer.id).expect("canonical id parses");
    assert_eq!(offer.id, virtual_instance_id(parsed_sku, parsed_slot));
    let alias = offer.id.replacen("vinst_", "vinst_0", 1);
    assert_ne!(alias, offer.id);
    assert_eq!(
        parse_virtual_instance_id(&alias),
        Some((parsed_sku, parsed_slot)),
        "non-canonical alias parses to the same offer slot"
    );
    assert!(
        world.vault_lookup_offer_instance(&offer.id).is_some(),
        "canonical offer resolves"
    );
    assert!(
        world.vault_lookup_offer_instance(&alias).is_none(),
        "non-canonical alias is not accepted by checkout lookup"
    );
    let quote = instance_quote(world, &offer, Some(&profile)).expect("instance quote");
    let duplicate_request = CheckoutRequest {
        items: vec![
            CheckoutLineRequest {
                instance_id: Some(offer.id.clone()),
                sku: None,
                qty: Some(1),
                expected_unit_price_cents: Some(quote.sale_cents),
            },
            CheckoutLineRequest {
                instance_id: Some(alias.clone()),
                sku: None,
                qty: Some(1),
                expected_unit_price_cents: Some(quote.sale_cents),
            },
        ],
        expected_total_cents: Some(quote.sale_cents.saturating_mul(2)),
        accept_changed: false,
    };
    let before = world.clone();
    let err = world
        .preview_checkout(&profile, &duplicate_request)
        .expect_err("canonical + alias should be a duplicate line");
    assert!(
        matches!(err, engine::WorldError::InvalidQty(ref msg) if msg.contains("duplicate")),
        "{err:?}"
    );
    let err = world
        .execute_checkout(&profile, &duplicate_request, world.world_time_ms)
        .expect_err("duplicate canonical alias checkout rejected");
    assert!(matches!(err, engine::WorldError::InvalidQty(_)));
    assert_eq!(*world, before, "duplicate rejection leaves world unchanged");

    let alias_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(alias),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: true,
    };
    let preview = world
        .preview_checkout(&profile, &alias_request)
        .expect("alias preview reports unavailable line");
    assert!(!preview.all_available);
    assert_eq!(preview.lines[0].available, 0);
    let err = world
        .execute_checkout(&profile, &alias_request, world.world_time_ms)
        .expect_err("alias checkout rejected before mutation");
    assert!(
        matches!(err, engine::WorldError::VaultOutOfStock { .. }),
        "{err:?}"
    );
    assert_eq!(
        *world, before,
        "failed alias checkout leaves world unchanged"
    );
}

#[test]
fn virtual_category_caps_and_buyback_guards_match_tracked_supply() {
    let mut fixture = synthetic_virtual_fixture_with_config(735, |content| {
        let stickers = content
            .config
            .vault
            .intake
            .category_caps
            .get_mut("stickers")
            .expect("stickers cap");
        stickers.max_units = 1_000;
        stickers.max_fvm_cents = 100_000;
        let rifles = content
            .config
            .vault
            .intake
            .category_caps
            .get_mut("rifles")
            .expect("rifles cap");
        rifles.max_units = 1_000;
        rifles.max_fvm_cents = 500_000;
    });
    let world = &mut fixture.world;
    let stickers = "stickers";
    // Virtual baseline stock tracks current market FVM for materialized SKUs
    // and the catalog seed valuation for untouched virtual SKUs; `sku_fvm_cents`
    // intentionally returns a live derived quote for all SKUs instead.
    let tracked_unit_fvm = |sku: &domain::catalog::Sku| -> i64 {
        world
            .market
            .skus
            .get(&sku.id)
            .map_or(sku.seed_price_cents.max(1), |state| state.fvm_cents.max(1))
    };
    let expected_units: u64 = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == stickers)
        .map(|sku| world.vault_stock_units(&sku.id))
        .sum();
    let expected_fvm: i64 = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == stickers)
        .map(|sku| {
            i64::try_from(world.vault_stock_units(&sku.id))
                .unwrap_or(i64::MAX)
                .saturating_mul(tracked_unit_fvm(sku))
        })
        .fold(0i64, i64::saturating_add);
    let total_tracked_fvm: i64 = fixture
        .catalog
        .skus
        .iter()
        .map(|sku| {
            i64::try_from(world.vault_stock_units(&sku.id))
                .unwrap_or(i64::MAX)
                .saturating_mul(tracked_unit_fvm(sku))
        })
        .fold(0i64, i64::saturating_add);
    let sticker_skus = u64::try_from(
        fixture
            .catalog
            .skus
            .iter()
            .filter(|sku| sku.category == stickers)
            .count(),
    )
    .expect("sticker sku count");
    let status = world.vault_category_cap_status(stickers);
    assert_eq!(status.units, expected_units);
    assert_eq!(status.fvm_cents, expected_fvm);
    assert_eq!(
        status.max_units,
        1_000 * sticker_skus / 82,
        "configured virtual cap scales with sticker SKU count"
    );
    assert_eq!(
        status.max_fvm_cents,
        100_000 * i64::try_from(sticker_skus).expect("sku count") / 82
    );
    let house_capital = world
        .vault
        .house
        .treasury
        .reserve_cents
        .max(0)
        .saturating_add(total_tracked_fvm)
        .max(1);
    assert_eq!(
        status.capital_share_bps,
        engine::valuation::mul_div_sat(expected_fvm.max(0), 10_000, house_capital)
    );
    assert!(
        status.at_cap,
        "virtual baseline stock must count toward caps"
    );
    assert_eq!(status.state, IntakeState::Full);
    assert_eq!(
        world.vault_category_supply_headroom_units(stickers, 100),
        0,
        "at-cap virtual category has no supply headroom"
    );
    // Buyback guard parity: an Open SKU in a Full category is still blocked.
    let profile = funded_profile(world, "Virtual Guard");
    let all_statuses = world.vault_all_category_statuses();
    let cap_sku = fixture
        .catalog
        .skus
        .iter()
        .find(|sku| {
            !sku.stackable
                && all_statuses
                    .get(&sku.category)
                    .is_some_and(|status| status.at_cap)
                && world.vault_effective_intake_state(&sku.id) == IntakeState::Open
        })
        .cloned()
        .expect("open unique in at-cap category");
    let instance_id = world
        .mint_instance(
            &profile,
            &cap_sku.id,
            100_000,
            cap_sku.wear.clone(),
            cap_sku.edition.clone(),
            1_000,
            "test_owned",
            None,
            None,
        )
        .expect("mint player instance");
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(instance_id),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    let balance_before = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let err = world
        .preview_buyback(&profile, &request)
        .expect_err("at-cap virtual category rejects buyback");
    assert!(
        matches!(err, engine::WorldError::VaultIntakeFull { .. }),
        "{err:?}"
    );
    let err = world
        .execute_buyback(&profile, &request, world.world_time_ms)
        .expect_err("at-cap virtual category rejects buyback execution");
    assert!(
        matches!(err, engine::WorldError::VaultIntakeFull { .. }),
        "{err:?}"
    );
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents,
        balance_before,
        "rejected capped buyback must not change player balance"
    );
}

#[test]
fn virtual_untouched_sku_buyback_materializes_pressure_state_and_moves_quotes() {
    let mut fixture = synthetic_virtual_fixture(742);
    let profile = funded_profile(&mut fixture.world, "Virtual Pressure");
    let stack_sku = ready_stackable_sku(&fixture.world, &fixture.catalog);
    let world = &mut fixture.world;
    assert!(
        !world.vault.skus.contains_key(&stack_sku),
        "fixture SKU should be untouched before buyback"
    );
    let base = sku_quote(world, &stack_sku, Some(&profile)).expect("base quote");
    let base_sale = base.sale_cents;
    let base_buyback = base.buyback_cents.expect("base buyback");
    world
        .mint_stack(&profile, &stack_sku, 1, 100, "test_owned", None, None)
        .expect("owned stack");
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    world
        .execute_buyback(&profile, &request, world.world_time_ms)
        .expect("virtual buyback");
    let state = world
        .vault
        .skus
        .get(&stack_sku)
        .expect("buyback materialized state for untouched virtual SKU");
    assert_eq!(state.buyback_pressure_bps, 300);
    let after = sku_quote(world, &stack_sku, Some(&profile)).expect("after quote");
    assert!(after.sale_cents < base_sale);
    assert!(
        after
            .buyback_cents
            .is_some_and(|quote| quote < base_buyback)
    );
}

#[test]
fn virtual_default_caps_leave_buyback_headroom_and_curated_stays_unscaled() {
    let mut fixture = synthetic_virtual_fixture(738);
    let statuses = fixture.world.vault_all_category_statuses();
    assert!(!statuses.is_empty());
    assert!(
        !statuses
            .values()
            .all(|status| status.at_cap || status.state == IntakeState::Full),
        "default virtual catalog must not start every category FULL/at-cap"
    );
    assert!(
        statuses.values().all(|status| !status.at_cap),
        "default virtual caps should leave headroom for every category: {statuses:?}"
    );
    let stickers = statuses.get("stickers").expect("stickers status");
    assert!(stickers.max_units > stickers.units);
    assert!(
        fixture
            .world
            .vault_category_supply_headroom_units("stickers", 100)
            > 0
    );

    let profile = funded_profile(&mut fixture.world, "Virtual Default Trader");
    let stack_sku = ready_stackable_sku(&fixture.world, &fixture.catalog);
    let category = fixture
        .catalog
        .sku(&stack_sku)
        .expect("stack meta")
        .category
        .clone();
    let world = &mut fixture.world;
    let initial_balance = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let units_before_checkout = world.vault_category_cap_status(&category).units;
    let _ = checkout_stack(world, &profile, &stack_sku, 2);
    assert_eq!(
        world.vault_category_cap_status(&category).units,
        units_before_checkout - 2
    );
    world.world_time_ms =
        world.world_time_ms + i64::try_from(world.rules.purchase_lock_ms).unwrap_or(0) + 1;
    let buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let availability = world.vault_buyback_availability(&profile, &stack_sku);
    assert!(
        availability.available,
        "default virtual buyback should be available: {availability:?}"
    );
    let preview = world
        .preview_buyback(&profile, &buyback)
        .expect("default virtual buyback preview");
    assert!(preview.total_cents > 0);
    let units_before_buyback = world.vault_category_cap_status(&category).units;
    let sold = world
        .execute_buyback(&profile, &buyback, world.world_time_ms)
        .expect("default virtual buyback executes");
    assert_eq!(sold.sold_stacks.len(), 1);
    assert_eq!(
        world.vault_category_cap_status(&category).units,
        units_before_buyback + 1
    );
    assert!(
        world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents
            < initial_balance,
        "buyback round-trip cannot create free money"
    );

    // Curated catalog (<6000 SKUs) keeps configured caps verbatim.
    let (curated, _) = common::market_world(T0);
    assert!(!curated.vault_virtual_stock_enabled());
    let configured = curated
        .rules
        .vault
        .intake
        .category_caps
        .get("stickers")
        .expect("curated stickers cap")
        .clone();
    let curated_status = curated.vault_category_cap_status("stickers");
    assert_eq!(curated_status.max_units, configured.max_units);
    assert_eq!(curated_status.max_fvm_cents, configured.max_fvm_cents);
    assert_eq!(
        curated_status.max_share_house_bps,
        i64::try_from(configured.max_share_house_bps).unwrap_or(1_500)
    );
}

#[test]
fn virtual_default_caps_reject_buyback_once_category_is_full() {
    let mut fixture = synthetic_virtual_fixture(740);
    let profile = funded_profile(&mut fixture.world, "Virtual Cap Guard");
    let stack_sku = ready_stackable_sku(&fixture.world, &fixture.catalog);
    let category = fixture
        .catalog
        .sku(&stack_sku)
        .expect("stack meta")
        .category
        .clone();
    let world = &mut fixture.world;
    let before = world.vault_category_cap_status(&category);
    assert!(
        !before.at_cap,
        "default caps start with headroom for {category}"
    );
    let filler_sku = fixture
        .catalog
        .skus
        .iter()
        .find(|sku| sku.category == category && sku.id != stack_sku)
        .expect("filler SKU in same category")
        .id
        .clone();
    world.vault.stock_units.insert(filler_sku, before.max_units);
    let capped = world.vault_category_cap_status(&category);
    assert!(capped.at_cap, "category reaches cap after stock fill");
    let _ = world
        .mint_stack(&profile, &stack_sku, 1, 100, "test_owned", None, None)
        .expect("player stack");
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let availability = world.vault_buyback_availability(&profile, &stack_sku);
    assert!(!availability.available);
    assert_eq!(availability.reason.as_deref(), Some("vault_intake_full"));
    let balance_before = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let units_before = world.vault_category_cap_status(&category).units;
    let stock_before = world.vault_stock_units(&stack_sku);
    let err = world
        .preview_buyback(&profile, &request)
        .expect_err("default at-cap category rejects preview");
    assert!(
        matches!(err, engine::WorldError::VaultIntakeFull { .. }),
        "{err:?}"
    );
    let err = world
        .execute_buyback(&profile, &request, world.world_time_ms)
        .expect_err("default at-cap category rejects execution");
    assert!(
        matches!(err, engine::WorldError::VaultIntakeFull { .. }),
        "{err:?}"
    );
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents,
        balance_before,
        "rejected default capped buyback must not change balance"
    );
    assert_eq!(
        world.vault_category_cap_status(&category).units,
        units_before
    );
    assert_eq!(world.vault_stock_units(&stack_sku), stock_before);
}

#[test]
fn virtual_scaled_share_cap_still_rejects_buyback_when_hit() {
    let mut fixture = synthetic_virtual_fixture_with_config(741, |content| {
        for cap in content.config.vault.intake.category_caps.values_mut() {
            cap.max_units = u64::MAX / 4;
            cap.max_fvm_cents = i64::MAX / 4;
        }
    });
    let profile = funded_profile(&mut fixture.world, "Virtual Share Guard");
    let category = "heavy";
    let sku_ids: Vec<String> = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == category)
        .map(|sku| sku.id.clone())
        .collect();
    assert!(sku_ids.len() >= 2, "need filler and target heavy SKUs");
    let target_sku = sku_ids
        .iter()
        .find(|sku| fixture.world.vault_effective_intake_state(sku) == IntakeState::Open)
        .cloned()
        .expect("open target heavy SKU");
    let filler_sku = sku_ids
        .iter()
        .find(|sku| **sku != target_sku)
        .cloned()
        .expect("filler heavy SKU");
    let target_meta = fixture
        .catalog
        .sku(&target_sku)
        .expect("target meta")
        .clone();
    let world = &mut fixture.world;
    assert_eq!(
        world.vault_effective_intake_state(&target_sku),
        IntakeState::Open
    );
    let initial = world.vault_category_cap_status(category);
    assert!(!initial.at_cap);
    assert_eq!(
        initial.max_share_house_bps, 1_500,
        "heavy keeps its configured scaled share cap"
    );
    assert!(initial.max_share_house_bps < 10_000);
    let unit_fvm = world.sku_fvm_cents(&filler_sku).max(1);
    let share_headroom = world.vault_category_supply_headroom_units(category, unit_fvm);
    assert!(share_headroom > 0);
    world.vault_adjust_stock(
        &filler_sku,
        i64::try_from(share_headroom.saturating_add(1)).expect("share headroom fits i64"),
    );
    let hit = world.vault_category_cap_status(category);
    assert!(hit.at_cap, "heavy category hits active share cap: {hit:?}");
    assert_eq!(hit.state, IntakeState::Full);
    assert!(hit.units < hit.max_units, "unit cap not hit");
    assert!(hit.fvm_cents < hit.max_fvm_cents, "FVM cap not hit");
    assert!(
        hit.capital_share_bps >= hit.max_share_house_bps,
        "share cap hit: {hit:?}"
    );
    assert!(
        hit.max_share_house_bps < 10_000,
        "active below 100% ceiling"
    );
    let availability = world.vault_buyback_availability(&profile, &target_sku);
    assert!(!availability.available);
    assert_eq!(availability.reason.as_deref(), Some("vault_intake_full"));
    let instance_id = world
        .mint_instance(
            &profile,
            &target_sku,
            100_000,
            target_meta.wear.clone(),
            target_meta.edition.clone(),
            1_000,
            "test_owned",
            None,
            None,
        )
        .expect("player unique instance");
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(instance_id),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    let balance_before = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let units_before = world.vault_category_cap_status(category).units;
    let stock_before = world.vault_stock_units(&target_sku);
    let err = world
        .preview_buyback(&profile, &request)
        .expect_err("share-capped category rejects preview");
    assert!(
        matches!(err, engine::WorldError::VaultIntakeFull { .. }),
        "{err:?}"
    );
    let err = world
        .execute_buyback(&profile, &request, world.world_time_ms)
        .expect_err("share-capped category rejects execution");
    assert!(
        matches!(err, engine::WorldError::VaultIntakeFull { .. }),
        "{err:?}"
    );
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents,
        balance_before,
        "rejected share-capped buyback must not change balance"
    );
    assert_eq!(
        world.vault_category_cap_status(category).units,
        units_before
    );
    assert_eq!(world.vault_stock_units(&target_sku), stock_before);
}

#[test]
fn virtual_all_full_category_becomes_full_without_cap_hit() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(736);
    let world = &mut fixture.world;
    let category = "stickers";
    let skus: Vec<String> = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == category)
        .map(|sku| sku.id.clone())
        .collect();
    assert!(!skus.is_empty());
    for sku in &skus {
        let hard = world.vault_hard_cap_units(sku).max(1);
        world.vault.stock_units.insert(sku.clone(), hard);
        world.vault_ensure_sku_state(sku).intake_state = IntakeState::Full;
    }
    let status = world.vault_category_cap_status(category);
    assert!(!status.at_cap, "relaxed caps should not be hit");
    assert_eq!(
        status.state,
        IntakeState::Full,
        "all-Full SKUs aggregate category Full"
    );
}

#[test]
fn virtual_clearance_candidates_are_bounded_and_virtual_aware() {
    let mut fixture = synthetic_virtual_fixture(737);
    let world = &mut fixture.world;
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
    assert!(
        world.vault_clearance_candidates().is_empty(),
        "fresh virtual stock starts at effective baseline below target, so no SKU is overstocked"
    );
    let overstocked_sku = ready_stackable_sku(world, &fixture.catalog);
    let soft = world.vault_soft_cap_units(&overstocked_sku);
    let current = world.vault_stock_units(&overstocked_sku);
    let delta = soft.saturating_add(1).saturating_sub(current).max(1);
    world.vault_adjust_stock(
        &overstocked_sku,
        i64::try_from(delta).expect("delta fits i64"),
    );
    let candidates = world.vault_clearance_candidates();
    assert!(!candidates.is_empty());
    assert!(
        candidates.len() <= 512,
        "virtual clearance candidates are bounded: {}",
        candidates.len()
    );
    for candidate in &candidates {
        assert!(
            candidate.stock_units > 0,
            "no zero-stock virtual candidates"
        );
        assert_eq!(
            candidate.stock_units,
            world.vault_stock_units(&candidate.sku)
        );
    }
    let untouched_open_unique = {
        let mut list: Vec<&str> = fixture
            .catalog
            .skus
            .iter()
            .filter(|sku| {
                !sku.stackable
                    && world.vault_effective_intake_state(&sku.id) == IntakeState::Open
                    && world.vault_stock_units(&sku.id) > 0
            })
            .map(|sku| sku.id.as_str())
            .collect();
        list.sort_unstable();
        list.remove(0)
    };
    assert!(
        candidates
            .iter()
            .all(|candidate| candidate.sku != untouched_open_unique),
        "untouched open unique is not flooded as a no-sales clearance candidate"
    );
    assert!(
        candidates
            .iter()
            .any(|candidate| candidate.sku == overstocked_sku),
        "overstocked virtual SKU is a clearance candidate"
    );
    let promo = world
        .refresh_vault_promos_tick()
        .expect("virtual clearance promo created from candidate");
    assert_eq!(promo.kind, "clearance");
    assert_eq!(promo.sku, overstocked_sku);
    assert!(promo.qty_limit > 0);
    assert!(world.vault_stock_units(&promo.sku) > 0);
}

#[test]
fn virtual_clearance_scan_skips_active_promo_cooldown_candidates() {
    let mut fixture = synthetic_virtual_fixture(739);
    let world = &mut fixture.world;
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
    let now = world.world_time_ms;
    let mut stackables: Vec<String> = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.stackable)
        .map(|sku| sku.id.clone())
        .collect();
    stackables.sort();
    assert!(
        stackables.len() >= 700,
        "enough stackables for cooldown cap"
    );
    let mut cooled = BTreeSet::new();
    for (index, sku) in stackables.iter().take(700).enumerate() {
        world.vault.stock_units.insert(sku.clone(), 1_000);
        if index < 512 {
            world.vault_ensure_sku_state(sku).last_promo_at_ms = Some(now);
            cooled.insert(sku.clone());
        }
    }
    let candidates = world.vault_clearance_candidates();
    assert!(candidates.len() <= 512);
    assert!(
        !candidates.is_empty(),
        "eligible candidates after the 512-candidate limit must not be hidden"
    );
    assert!(
        candidates
            .iter()
            .all(|candidate| !cooled.contains(&candidate.sku)),
        "virtual clearance scan returned a candidate still in promo cooldown"
    );
    let promo = world
        .refresh_vault_promos_tick()
        .expect("cooldown-aware clearance candidate creates promo");
    assert_eq!(promo.kind, "clearance");
    assert!(!cooled.contains(&promo.sku));
}

#[test]
fn virtual_stack_checkout_buyback_and_unique_buyback_update_supply() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(732);
    let profile = funded_profile(&mut fixture.world, "Virtual Supply Trader");
    let stack_sku = ready_stackable_sku(&fixture.world, &fixture.catalog);
    let unique_sku = fixture.unique_sku.clone();
    let world = &mut fixture.world;
    let initial_balance = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let stack_category = fixture
        .catalog
        .sku(&stack_sku)
        .expect("stack meta")
        .category
        .clone();
    let stack_stock_before = world.vault_stock_units(&stack_sku);
    let bought_stack = checkout_stack(world, &profile, &stack_sku, 3);
    assert_eq!(bought_stack.purchased_stacks.len(), 1);
    let stack_id = bought_stack.purchased_stacks[0].stack_id.clone();
    let player_stack = world
        .inventory
        .stacks
        .get(&stack_id)
        .expect("player stack")
        .clone();
    assert_eq!(player_stack.owner_id, profile);
    assert_eq!(player_stack.qty, 3);
    assert_eq!(
        player_stack.cost_basis_total_cents,
        bought_stack.total_cents
    );
    assert_eq!(player_stack.source, "vault");
    assert_eq!(world.vault_concrete_house_qty(&stack_sku), 0);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_stock_before - 3);

    // Vault checkout acquisition blocks Market only: same-platform Vault
    // buyback is available immediately while a Market sell is locked until
    // the purchase lock expires.
    assert_eq!(
        player_stack.lock_scope,
        domain::enums::LockScope::Market,
        "Vault checkout blocks Market only"
    );
    assert_eq!(
        world
            .plan_sell_for(
                domain::enums::TradePlatform::Market,
                &profile,
                &stack_sku,
                true,
                1,
                None,
            )
            .expect_err("market blocked")
            .code(),
        "item_locked"
    );
    let stack_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(2),
            stack_id: None,
        }],
    };
    let immediate_buyback = world
        .preview_buyback(&profile, &stack_buyback)
        .expect("same-platform buyback preview allowed immediately");
    assert_eq!(
        immediate_buyback.total_cents,
        immediate_buyback.lines[0].unit_price_cents * 2
    );
    world.world_time_ms = T0 + i64::try_from(world.rules.purchase_lock_ms).unwrap_or(0) + 1;
    let category_units_before_buyback = world.vault_category_cap_status(&stack_category).units;
    let preview = world
        .preview_buyback(&profile, &stack_buyback)
        .expect("stack buyback preview");
    assert_eq!(preview.total_cents, preview.lines[0].unit_price_cents * 2);
    let sold = world
        .execute_buyback(&profile, &stack_buyback, world.world_time_ms)
        .expect("stack buyback");
    assert_eq!(sold.sold_stacks.len(), 1);
    assert_eq!(sold.sold_stacks[0].qty, 2);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_stock_before - 1);
    assert_eq!(world.vault_concrete_house_qty(&stack_sku), 2);
    let category_units_after_buyback = world.vault_category_cap_status(&stack_category).units;
    assert_eq!(
        category_units_after_buyback,
        category_units_before_buyback.saturating_add(2),
        "buyback adds tracked stock once (no virtual baseline double count)"
    );
    let concrete_house: u64 = world
        .inventory
        .stacks
        .values()
        .filter(|stack| {
            stack.owner_id == HOUSE_RETAIL_ACTOR
                && stack.sku == stack_sku
                && stack.qty > 0
                && stack.source == "vault_buyback"
        })
        .map(|stack| stack.qty)
        .sum();
    assert_eq!(concrete_house, 2);
    // Checkout consumes the concrete house stack first.
    let _ = checkout_stack(world, &profile, &stack_sku, 1);
    assert_eq!(world.vault_concrete_house_qty(&stack_sku), 1);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_stock_before - 2);

    // Unique virtual offer checkout then buyback creates one concrete house instance.
    let unique_stock_before = world.vault_stock_units(&unique_sku);
    let offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let quote = instance_quote(world, &offer, Some(&profile)).expect("instance quote");
    let unique_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: false,
    };
    let unique_bought = world
        .execute_checkout(&profile, &unique_request, world.world_time_ms)
        .expect("unique checkout");
    let instance_id = unique_bought.purchased_instances[0].clone();
    world.world_time_ms =
        world.world_time_ms + i64::try_from(world.rules.purchase_lock_ms).unwrap_or(0) + 1;
    let unique_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(instance_id.clone()),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    let unique_preview = world
        .preview_buyback(&profile, &unique_buyback)
        .expect("unique buyback preview");
    assert!(unique_preview.total_cents <= quote.sale_cents);
    let unique_sold = world
        .execute_buyback(&profile, &unique_buyback, world.world_time_ms)
        .expect("unique buyback");
    assert_eq!(unique_sold.sold_instances, vec![instance_id.clone()]);
    assert_eq!(world.vault_stock_units(&unique_sku), unique_stock_before);
    assert_eq!(world.vault_concrete_house_qty(&unique_sku), 1);
    let house_instance = world.instance(&instance_id).expect("house instance");
    assert_eq!(house_instance.owner_id, HOUSE_RETAIL_ACTOR);
    let listed = world.vault_available_offer_instances(&unique_sku);
    assert_eq!(
        u64::try_from(listed.len()).unwrap_or(0),
        unique_stock_before
    );
    assert!(listed.iter().any(|item| item.id == instance_id));
    // Round-trip cannot create free money (purchase lock/buyback guard).
    let final_balance = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    assert!(final_balance < initial_balance);
    // No duplicate virtual offer ids in the listed book.
    let ids: BTreeSet<&str> = listed.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids.len(), listed.len());
}

#[test]
fn virtual_tick_catchup_and_snapshot_restart_roundtrip_preserve_state() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(733);
    let profile = funded_profile(&mut fixture.world, "Virtual Restart");
    let stack_sku = ready_stackable_sku(&fixture.world, &fixture.catalog);
    let unique_sku = fixture.unique_sku.clone();
    let world = &mut fixture.world;
    let stack_before = world.vault_stock_units(&stack_sku);
    let unique_before = world.vault_stock_units(&unique_sku);
    let _ = checkout_stack(world, &profile, &stack_sku, 2);
    let offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let quote = instance_quote(world, &offer, Some(&profile)).expect("quote");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: false,
    };
    let bought = world
        .execute_checkout(&profile, &request, world.world_time_ms)
        .expect("unique checkout");
    let purchased_id = bought.purchased_instances[0].clone();
    let tick_ms = world.rules.tick_ms.max(1);
    let summary = world.catch_up_offline(world.last_clock_real_ms + tick_ms);
    assert!(summary.ticks >= 1, "catch-up crossed a tick");
    assert!(
        world.vault.skus.len() < 256,
        "vault SKU states remain sparse: {}",
        world.vault.skus.len()
    );
    assert!(
        world.vault.stock_units.len() < 256,
        "vault stock overrides remain sparse: {}",
        world.vault.stock_units.len()
    );
    let sold_slots = world.vault_virtual_sold_slots(&unique_sku);
    assert!(sold_slots.contains(&0));
    assert_eq!(world.vault_stock_units(&stack_sku), stack_before - 2);
    assert_eq!(world.vault_stock_units(&unique_sku), unique_before - 1);
    assert!(world.instance(&purchased_id).is_some());
    let encoded =
        serde_json::to_vec(&world.to_snapshot_value().expect("snapshot")).expect("encode snapshot");
    assert!(encoded.len() < 8 * 1024 * 1024);
    let loaded_main =
        World::from_snapshot_value(world.to_snapshot_value().expect("snapshot value"))
            .expect("decode snapshot");
    let mut loaded = loaded_main;
    loaded
        .hydrate_loaded_snapshot(&fixture.catalog, &fixture.content)
        .expect("hydrate loaded snapshot");
    assert!(loaded.vault_virtual_stock_enabled());
    assert_eq!(loaded.vault.skus, world.vault.skus);
    assert_eq!(loaded.vault.stock_units, world.vault.stock_units);
    assert_eq!(
        loaded.vault_stock_units(&stack_sku),
        world.vault_stock_units(&stack_sku)
    );
    assert_eq!(
        loaded.vault_stock_units(&unique_sku),
        world.vault_stock_units(&unique_sku)
    );
    assert_eq!(loaded.vault_virtual_sold_slots(&unique_sku), sold_slots);
    assert_eq!(
        loaded.instance(&purchased_id).map(|instance| {
            (
                instance.owner_id.clone(),
                instance.float_micro,
                instance.pattern_seed,
                instance.lock_kind,
            )
        }),
        world.instance(&purchased_id).map(|instance| {
            (
                instance.owner_id.clone(),
                instance.float_micro,
                instance.pattern_seed,
                instance.lock_kind,
            )
        })
    );
    assert_eq!(loaded, *world);
    // Restart remains fully functional for virtual checkouts.
    let stack_after = loaded.vault_stock_units(&stack_sku);
    let _ = checkout_stack(&mut loaded, &profile, &stack_sku, 1);
    assert_eq!(loaded.vault_stock_units(&stack_sku), stack_after - 1);
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_supply_tiers_drive_virtual_stock_and_rotation_fallback_deterministically() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(742);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let fallback_sku = fixture
        .catalog
        .skus
        .iter()
        .find(|sku| sku.market_hash_name.is_none())
        .map(|sku| sku.id.clone())
        .expect("unmapped catalog SKU");
    let stack_fallback = fixture.world.vault_stock_units(&stack_sku);
    let unique_fallback = fixture.world.vault_stock_units(&unique_sku);
    let fallback_stock = fixture.world.vault_stock_units(&fallback_sku);
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let unique_name = sku_market_hash_name(&fixture.catalog, &unique_sku);
    let book = pb_book(vec![
        pb_unavailable(&stack_name),
        pb_live(&unique_name, 501, 1_000),
    ]);
    let outcome = fixture
        .world
        .apply_pricebook(&book, &"a".repeat(64))
        .expect("apply tier book");
    assert!(outcome.is_applied());
    let world = &fixture.world;
    assert_eq!(
        world.applied_supply_tier(&stack_sku),
        Some(SupplyTier::Finite)
    );
    assert_eq!(
        world.applied_supply_tier(&unique_sku),
        Some(SupplyTier::Abundant)
    );
    assert_eq!(world.applied_supply_tier(&fallback_sku), None);
    let stack_expected = SupplyTier::Finite.effective_base_units(true, "stickers", 33, 0);
    assert_eq!(stack_expected, 0);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_expected);
    let unique_meta = world.catalog.sku(&unique_sku).expect("unique meta").clone();
    let unique_expected = SupplyTier::Abundant.effective_base_units(
        false,
        &unique_meta.category,
        1_000,
        world.catalog.sku_rarity_tier(&unique_meta),
    );
    assert_eq!(
        unique_expected, 8,
        "$10 unique is capped at 8 units by the price band"
    );
    assert_eq!(world.vault_stock_units(&unique_sku), unique_expected);
    assert_eq!(
        world.vault_stock_units(&fallback_sku),
        fallback_stock,
        "unmapped SKU keeps deterministic seed-range fallback stock"
    );
    assert_eq!(
        world.vault_virtual_base_stock_for(&stack_sku),
        Some(stack_expected)
    );
    assert_eq!(
        world.vault_virtual_base_stock_for(&unique_sku),
        Some(unique_expected)
    );
    assert_eq!(world.vault_target_units_micro(&stack_sku), 1_000_000);
    assert_eq!(
        world.vault_target_units_micro(&unique_sku),
        i64::try_from(unique_expected + 1)
            .expect("target fits")
            .saturating_mul(1_000_000)
    );
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Open
    );
    assert_eq!(
        world.vault_effective_intake_state(&unique_sku),
        IntakeState::Open
    );
    let stack_state = world.vault_effective_sku_state(&stack_sku);
    assert_eq!(stack_state.target_units_micro, 1_000_000);
    assert_eq!(stack_state.intake_state, IntakeState::Open);
    let quote = sku_quote(world, &unique_sku, None).expect("unique quote");
    assert_eq!(quote.stock_units, unique_expected);
    assert!(quote.sale_cents > 0 && quote.buyback_cents.is_some());
    let offers = world.vault_available_offer_instances(&unique_sku);
    assert_eq!(
        offers.len(),
        usize::try_from(unique_expected).expect("fits")
    );
    assert_eq!(
        offers,
        world.vault_available_offer_instances(&unique_sku),
        "deterministic offer list"
    );
    let ids: BTreeSet<&str> = offers.iter().map(|offer| offer.id.as_str()).collect();
    assert_eq!(ids.len(), offers.len());

    // Identical seed + book yields byte-identical virtual stock and offers.
    let mut twin = synthetic_virtual_fixture_relaxed_caps(742);
    twin.world
        .apply_pricebook(&book, &"a".repeat(64))
        .expect("apply twin book");
    assert_eq!(
        twin.world.to_snapshot_value().expect("twin snapshot"),
        fixture.world.to_snapshot_value().expect("snapshot"),
        "PriceBook supply tiers are deterministic across identical worlds"
    );
    assert_eq!(
        twin.world.vault_available_offer_instances(&unique_sku),
        offers
    );

    // Format-0 snapshots still hydrate as fallback and upgrade on same apply.
    let world = &mut fixture.world;
    let rotated = pb_book(vec![pb_live(&unique_name, 6, 1_000)]);
    world
        .apply_pricebook(&rotated, &"b".repeat(64))
        .expect("rotate book");
    assert!(
        !world.market.supply_tiers.is_empty(),
        "rotation rebuilds tiers for every catalog SKU matching the remaining entry"
    );
    assert_eq!(world.applied_supply_tier(&stack_sku), None);
    assert_eq!(
        world.applied_supply_tier(&unique_sku),
        Some(SupplyTier::Thin)
    );
    assert_eq!(
        world.vault_stock_units(&stack_sku),
        stack_fallback,
        "removed tier metadata restores deterministic fallback stock"
    );
    let rotated_unique_expected = SupplyTier::Thin.effective_base_units(
        false,
        &unique_meta.category,
        1_000,
        world.catalog.sku_rarity_tier(&unique_meta),
    );
    assert_eq!(
        world.vault_stock_units(&unique_sku),
        rotated_unique_expected
    );
    assert_eq!(rotated_unique_expected, 3);
    assert_eq!(world.vault_stock_units(&fallback_sku), fallback_stock);
    assert!((1..=6).contains(&unique_fallback));
    assert!(
        (10..=60).contains(&stack_fallback),
        "unmapped sticker fallback stays in [10, 60]"
    );
    assert_eq!(
        world.vault_target_units_micro(&stack_sku),
        i64::try_from(stack_fallback + 1)
            .expect("fallback fits")
            .saturating_mul(1_000_000),
        "fallback sticker target is fallback baseline + 1"
    );
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Open
    );
    let summary = world.applied_pricebook.as_ref().expect("summary");
    let mapped = u64::try_from(world.market.supply_tiers.len()).expect("mapped count");
    assert_eq!(summary.supply_tier_mapped, mapped);
    assert_eq!(summary.supply_tier_counts[2], mapped);
    assert_eq!(
        world.vault_available_offer_instances(&unique_sku).len(),
        usize::try_from(rotated_unique_expected).expect("fits")
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_supply_tiers_transaction_restart_catchup_and_no_restock() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(743);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let finite_sku = "sticker-14_stack".to_string();
    assert!(fixture.catalog.sku(&finite_sku).is_some());
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let unique_name = sku_market_hash_name(&fixture.catalog, &unique_sku);
    let finite_name = sku_market_hash_name(&fixture.catalog, &finite_sku);
    let book = pb_book(vec![
        pb_live(&stack_name, 501, 1_000),
        pb_live(&unique_name, 501, 1_000),
        pb_unavailable(&finite_name),
    ]);
    fixture
        .world
        .apply_pricebook(&book, &"c".repeat(64))
        .expect("apply tier book");
    {
        let world = &fixture.world;
        assert_eq!(
            world.vault_stock_units(&stack_sku),
            8,
            "abundant sticker at $10 is capped to 8 units"
        );
        assert_eq!(
            world.vault_stock_units(&unique_sku),
            8,
            "abundant unique at $10 is capped to 8 units"
        );
        assert_eq!(
            world.vault_stock_units(&finite_sku),
            0,
            "tier-0 finite sticker starts empty"
        );
    }
    let profile = funded_profile(&mut fixture.world, "PriceBook Supply Trader");
    let world = &mut fixture.world;
    let initial_balance = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let _ = checkout_stack(world, &profile, &stack_sku, 3);
    assert_eq!(world.vault_stock_units(&stack_sku), 5);
    let offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let quote = instance_quote(world, &offer, Some(&profile)).expect("unique quote");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: false,
    };
    let bought = world
        .execute_checkout(&profile, &request, world.world_time_ms)
        .expect("unique checkout");
    assert_eq!(world.vault_stock_units(&unique_sku), 7);
    // Tier-0 finite supply starts at 0, accepts a buyback to 1 and sells back
    // down to the zero floor.
    world
        .mint_stack(&profile, &finite_sku, 1, 100, "test_owned", None, None)
        .expect("player finite stack");
    let finite_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(finite_sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    world
        .execute_buyback(&profile, &finite_buyback, world.world_time_ms)
        .expect("buyback creates finite tier-0 supply");
    assert_eq!(world.vault_stock_units(&finite_sku), 1);
    let _ = checkout_stack(world, &profile, &finite_sku, 1);
    assert_eq!(
        world.vault_stock_units(&finite_sku),
        0,
        "tier-0 finite sticker floor decrements back to zero"
    );
    world.world_time_ms =
        world.world_time_ms + i64::try_from(world.rules.purchase_lock_ms).unwrap_or(0) + 1;
    let stack_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(2),
            stack_id: None,
        }],
    };
    let stack_preview = world
        .preview_buyback(&profile, &stack_buyback)
        .expect("stack buyback preview");
    assert!(stack_preview.total_cents > 0);
    world
        .execute_buyback(&profile, &stack_buyback, world.world_time_ms)
        .expect("stack buyback");
    assert_eq!(world.vault_stock_units(&stack_sku), 7);
    let unique_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(bought.purchased_instances[0].clone()),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    let unique_preview = world
        .preview_buyback(&profile, &unique_buyback)
        .expect("unique buyback preview");
    assert!(unique_preview.total_cents <= quote.sale_cents);
    world
        .execute_buyback(&profile, &unique_buyback, world.world_time_ms)
        .expect("unique buyback");
    assert_eq!(world.vault_stock_units(&unique_sku), 8);
    let final_balance = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    assert!(
        final_balance < initial_balance,
        "checkout/buyback round-trip cannot create free money"
    );

    // Catch-up ticks keep the applied tiers, sparse vault state and finite
    // tier-0 supply (campaigns/events must not restock it virtually).
    let tick_ms = world.rules.tick_ms.max(1);
    let summary = world.catch_up_offline(world.last_clock_real_ms + tick_ms);
    assert!(summary.ticks >= 1, "catch-up crossed a tick");
    assert_eq!(world.vault_stock_units(&finite_sku), 0);
    assert_eq!(world.vault_stock_units(&stack_sku), 7);
    assert_eq!(world.vault_stock_units(&unique_sku), 8);
    assert_eq!(
        world.applied_supply_tier(&finite_sku),
        Some(SupplyTier::Finite)
    );
    assert!(world.vault.skus.len() < 256);
    assert!(world.vault.stock_units.len() < 256);

    let snapshot_value = world.to_snapshot_value().expect("snapshot");
    assert!(snapshot_value["market"].get("supply_tiers").is_some());
    let encoded = serde_json::to_vec(&snapshot_value).expect("encode snapshot");
    assert!(encoded.len() < 8 * 1024 * 1024);
    let mut loaded = World::from_snapshot_value(snapshot_value).expect("decode snapshot");
    loaded
        .hydrate_loaded_snapshot(&fixture.catalog, &fixture.content)
        .expect("hydrate loaded snapshot");
    assert_eq!(
        loaded, *world,
        "restart preserves supply tiers and sparse state"
    );
    assert_eq!(
        loaded.market.supply_tiers, world.market.supply_tiers,
        "persisted supply metadata restores tier stock"
    );
    assert_eq!(loaded.vault_stock_units(&unique_sku), 8);
    assert_eq!(loaded.vault_stock_units(&finite_sku), 0);
    let stack_after = loaded.vault_stock_units(&stack_sku);
    let _ = checkout_stack(&mut loaded, &profile, &stack_sku, 1);
    assert_eq!(loaded.vault_stock_units(&stack_sku), stack_after - 1);
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_tier_rotation_reconciles_stack_overrides_and_unique_sold_slots() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(750);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let unique_name = sku_market_hash_name(&fixture.catalog, &unique_sku);
    let high_book = pb_book(vec![
        pb_live(&stack_name, 501, 1_000),
        pb_live(&unique_name, 501, 1_000),
    ]);
    let low_book = pb_book(vec![
        pb_unavailable(&stack_name),
        pb_unavailable(&unique_name),
    ]);
    fixture
        .world
        .apply_pricebook(&high_book, &"1".repeat(64))
        .expect("apply high tiers");
    let world = &mut fixture.world;
    {
        assert_eq!(world.vault_stock_units(&stack_sku), 8);
        assert_eq!(world.vault_stock_units(&unique_sku), 8);
    }
    let profile = funded_profile(world, "Tier Rotation Trader");
    let initial_balance = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let _ = checkout_stack(world, &profile, &stack_sku, 3);
    assert_eq!(world.vault_stock_units(&stack_sku), 5);
    let offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let (_, slot) = parse_virtual_instance_id(&offer.id).expect("virtual id parses");
    assert_eq!(slot, 0);
    let quote = instance_quote(world, &offer, Some(&profile)).expect("instance quote");
    let unique_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: false,
    };
    world
        .execute_checkout(&profile, &unique_request, world.world_time_ms)
        .expect("unique checkout");
    assert_eq!(world.vault_stock_units(&stack_sku), 5);
    assert_eq!(world.vault_stock_units(&unique_sku), 7);
    assert!(world.vault_virtual_sold_slots(&unique_sku).contains(&0));

    let balance_before_rotate = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    world
        .apply_pricebook(&low_book, &"2".repeat(64))
        .expect("shrink to finite tier");
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents,
        balance_before_rotate,
        "artifact rotation must not change wallets"
    );
    assert_eq!(
        world.vault_stock_units(&stack_sku),
        0,
        "finite tier reconciliation clamps sold virtual units to the zero floor"
    );
    assert_eq!(world.vault_stock_units(&unique_sku), 0);
    assert_eq!(
        world.vault_virtual_sold_slots(&unique_sku),
        BTreeSet::from([0]),
        "sold slot identity is preserved across rotation"
    );
    assert!(
        world
            .vault_available_offer_instances(&unique_sku)
            .is_empty(),
        "no virtual offers may exceed the reconciled finite stock"
    );
    assert_eq!(
        sku_quote(world, &unique_sku, None)
            .expect("unique quote")
            .stock_units,
        0
    );
    let stack_quote = sku_quote(world, &stack_sku, Some(&profile)).expect("stack quote");
    assert_eq!(stack_quote.stock_units, 0);
    let stale_checkout = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: Some(stack_quote.sale_cents),
        }],
        expected_total_cents: None,
        accept_changed: true,
    };
    let preview = world
        .preview_checkout(&profile, &stale_checkout)
        .expect("preview");
    assert!(!preview.all_available);
    assert_eq!(preview.lines[0].available, 0);
    let err = world
        .execute_checkout(&profile, &stale_checkout, world.world_time_ms)
        .expect_err("stale virtual stack stock must not be sellable");
    assert!(matches!(err, engine::WorldError::VaultOutOfStock { .. }));
    for category in ["stickers", "rifles"] {
        let expected_units: u64 = fixture
            .catalog
            .skus
            .iter()
            .filter(|sku| sku.category == category)
            .map(|sku| world.vault_stock_units(&sku.id))
            .fold(0u64, u64::saturating_add);
        assert_eq!(
            world.vault_category_cap_status(category).units,
            expected_units,
            "{category} caps count reconciled stock"
        );
    }

    // Growing back preserves the cumulative virtual sales (sold 3 of 8 -> 5,
    // never reissuing freed stock even after repeated shrink/grow cycles).
    world
        .apply_pricebook(&high_book, &"3".repeat(64))
        .expect("grow back to abundant tier");
    assert_eq!(
        world.vault.skus[&stack_sku].virtual_sold_units,
        Some(3),
        "cumulative virtual stack sold units persist across rotation"
    );
    assert_eq!(world.vault_stock_units(&stack_sku), 5);
    assert_eq!(
        sku_quote(world, &stack_sku, Some(&profile))
            .expect("stack quote")
            .stock_units,
        5
    );
    assert_eq!(world.vault_stock_units(&unique_sku), 7);
    for cycle in 0..2_u64 {
        let low_sha = format!("{:064x}", 100 + cycle * 2);
        let high_sha = format!("{:064x}", 101 + cycle * 2);
        world
            .apply_pricebook(&low_book, &low_sha)
            .expect("repeated shrink to finite tier");
        assert_eq!(world.vault_stock_units(&stack_sku), 0);
        assert_eq!(world.vault_stock_units(&unique_sku), 0);
        assert_eq!(world.vault.skus[&stack_sku].virtual_sold_units, Some(3));
        world
            .apply_pricebook(&high_book, &high_sha)
            .expect("repeated grow back to abundant tier");
        assert_eq!(
            world.vault_stock_units(&stack_sku),
            5,
            "repeated shrink/grow must not reissue sold stack units"
        );
        assert_eq!(
            sku_quote(world, &stack_sku, Some(&profile))
                .expect("stack quote")
                .stock_units,
            5
        );
        assert_eq!(world.vault_stock_units(&unique_sku), 7);
        let offers = world.vault_available_offer_instances(&unique_sku);
        assert_eq!(offers.len(), 7);
        assert_eq!(
            sku_quote(world, &unique_sku, None)
                .expect("unique quote")
                .stock_units,
            7
        );
        let slots: BTreeSet<u32> = offers
            .iter()
            .map(|offer| {
                parse_virtual_instance_id(&offer.id)
                    .expect("virtual id parses")
                    .1
            })
            .collect();
        assert_eq!(slots, (1..=7).collect::<BTreeSet<u32>>());
        assert_eq!(
            world
                .profile(&profile)
                .expect("profile")
                .balances
                .vault_cents,
            balance_before_rotate,
            "rotation cycles never create wallet stock"
        );
    }
    assert!(balance_before_rotate < initial_balance);
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_tier_rotation_preserves_concrete_house_stock() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(751);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let unique_name = sku_market_hash_name(&fixture.catalog, &unique_sku);
    let high_book = pb_book(vec![
        pb_live(&stack_name, 501, 1_000),
        pb_live(&unique_name, 501, 1_000),
    ]);
    let low_book = pb_book(vec![
        pb_unavailable(&stack_name),
        pb_unavailable(&unique_name),
    ]);
    fixture
        .world
        .apply_pricebook(&high_book, &"4".repeat(64))
        .expect("apply high tiers");
    let profile = funded_profile(&mut fixture.world, "Concrete Rotation Trader");
    let unique_meta = fixture
        .catalog
        .sku(&unique_sku)
        .cloned()
        .expect("unique meta");
    let stack_seed = fixture
        .catalog
        .sku(&stack_sku)
        .map_or(100, |meta| meta.seed_price_cents.max(1));
    let world = &mut fixture.world;
    let _ = world
        .mint_stack(
            &profile,
            &stack_sku,
            2,
            stack_seed.saturating_mul(2),
            "test_owned",
            None,
            None,
        )
        .expect("player stack");
    let instance_id = world
        .mint_instance(
            &profile,
            &unique_sku,
            100_000,
            unique_meta.wear.clone(),
            unique_meta.edition.clone(),
            1_000,
            "test_owned",
            None,
            None,
        )
        .expect("player unique");
    let stack_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(2),
            stack_id: None,
        }],
    };
    let _ = world
        .execute_buyback(&profile, &stack_buyback, world.world_time_ms)
        .expect("stack buyback");
    let unique_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(instance_id.clone()),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    let _ = world
        .execute_buyback(&profile, &unique_buyback, world.world_time_ms)
        .expect("unique buyback");
    assert_eq!(world.vault_stock_units(&stack_sku), 10);
    assert_eq!(world.vault_concrete_house_qty(&stack_sku), 2);
    assert_eq!(world.vault_stock_units(&unique_sku), 9);
    assert_eq!(world.vault_concrete_house_qty(&unique_sku), 1);

    world
        .apply_pricebook(&low_book, &"5".repeat(64))
        .expect("shrink to finite tier");
    assert_eq!(world.vault_concrete_house_qty(&stack_sku), 2);
    assert_eq!(world.vault_concrete_house_qty(&unique_sku), 1);
    assert_eq!(
        world.vault_stock_units(&stack_sku),
        2,
        "concrete 2 + new finite sticker virtual baseline 0"
    );
    assert_eq!(
        world.vault_stock_units(&unique_sku),
        1,
        "concrete 1 + new finite virtual baseline 0"
    );
    let stack_quote = sku_quote(world, &stack_sku, Some(&profile)).expect("stack quote");
    assert_eq!(stack_quote.stock_units, 2);
    let too_much = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(3),
            expected_unit_price_cents: Some(stack_quote.sale_cents),
        }],
        expected_total_cents: None,
        accept_changed: false,
    };
    let preview = world
        .preview_checkout(&profile, &too_much)
        .expect("stack preview");
    assert_eq!(preview.lines[0].available, 2);
    assert!(!preview.lines[0].valid);
    let offers = world.vault_available_offer_instances(&unique_sku);
    assert_eq!(offers.len(), 1);
    assert!(
        offers.iter().any(|offer| offer.id == instance_id),
        "concrete house instance remains offerable"
    );
    assert_eq!(
        sku_quote(world, &unique_sku, None)
            .expect("unique quote")
            .stock_units,
        1
    );
    for (category, sku) in [("stickers", &stack_sku), ("rifles", &unique_sku)] {
        let expected_units: u64 = fixture
            .catalog
            .skus
            .iter()
            .filter(|meta| meta.category == category)
            .map(|meta| world.vault_stock_units(&meta.id))
            .fold(0u64, u64::saturating_add);
        let status = world.vault_category_cap_status(category);
        assert_eq!(status.units, expected_units, "{category} caps aligned");
        assert!(world.vault_stock_units(sku) <= status.units);
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_tier_rotation_recomputes_materialized_intake_state_open_full() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(752);
    let stack_sku = fixture.stack_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let high_book = pb_book(vec![pb_live(&stack_name, 501, 1_000)]);
    let low_book = pb_book(vec![pb_unavailable(&stack_name)]);
    fixture
        .world
        .apply_pricebook(&high_book, &"6".repeat(64))
        .expect("apply high tier");
    let profile = funded_profile(&mut fixture.world, "Intake Rotation Trader");
    let stack_seed = fixture
        .catalog
        .sku(&stack_sku)
        .map_or(100, |meta| meta.seed_price_cents.max(1));
    let world = &mut fixture.world;
    world.rules.vault.intake.quota.base_units_per_window = 1_000;
    world.rules.vault.intake.quota.per_sku_units_per_window = 1_000;
    let _ = world
        .mint_stack(
            &profile,
            &stack_sku,
            2,
            stack_seed.saturating_mul(2),
            "test_owned",
            None,
            None,
        )
        .expect("player stack");
    let buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(2),
            stack_id: None,
        }],
    };
    let _ = world
        .execute_buyback(&profile, &buyback, world.world_time_ms)
        .expect("buyback 2 concrete units");
    assert_eq!(world.vault_stock_units(&stack_sku), 10);
    assert_eq!(world.vault_concrete_house_qty(&stack_sku), 2);
    let _ = world.refresh_vault_intake_sku(&stack_sku, world.world_time_ms);
    assert_eq!(
        world
            .vault
            .skus
            .get(&stack_sku)
            .expect("materialized state")
            .intake_state,
        IntakeState::Open
    );
    let open_since = world.vault.skus[&stack_sku].state_since_ms;

    // Open -> Full on shrink to finite sticker tier 0: stock becomes
    // concrete(2) + max(0 - sold(0), 0) = 2, which reaches the tier-0 hard cap 2.
    world.world_time_ms = world.world_time_ms.saturating_add(1_000);
    world
        .apply_pricebook(&low_book, &"7".repeat(64))
        .expect("shrink to finite tier");
    assert_eq!(world.vault_stock_units(&stack_sku), 2);
    let full_state = world
        .vault
        .skus
        .get(&stack_sku)
        .expect("materialized state");
    assert_eq!(full_state.intake_state, IntakeState::Full);
    assert_eq!(full_state.state_since_ms, world.world_time_ms);
    assert_ne!(full_state.state_since_ms, open_since);
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Full
    );
    let quote = sku_quote(world, &stack_sku, Some(&profile)).expect("quote");
    assert_eq!(quote.stock_units, 2);
    assert_eq!(quote.intake_state, IntakeState::Full);
    assert!(quote.buyback_cents.is_none());
    let availability = world.vault_buyback_availability(&profile, &stack_sku);
    assert!(!availability.available);
    assert_eq!(availability.reason.as_deref(), Some("vault_intake_full"));
    let _ = world
        .mint_stack(
            &profile,
            &stack_sku,
            1,
            stack_seed,
            "test_owned",
            None,
            None,
        )
        .expect("player stack for rejected buyback");
    let one_back = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let rejected = world
        .preview_buyback(&profile, &one_back)
        .expect_err("full materialized state rejects buyback preview");
    assert!(matches!(
        rejected,
        engine::WorldError::VaultIntakeFull { .. }
    ));

    // Full -> Open on growth back to abundant tier: concrete(2) + virtual(8)
    // = 10, below the new soft cap, so buyback opens again immediately.
    world.world_time_ms = world.world_time_ms.saturating_add(1_000);
    world
        .apply_pricebook(&high_book, &"8".repeat(64))
        .expect("grow back to abundant tier");
    assert_eq!(world.vault_stock_units(&stack_sku), 10);
    let open_state = world
        .vault
        .skus
        .get(&stack_sku)
        .expect("materialized state");
    assert_eq!(open_state.intake_state, IntakeState::Open);
    assert_eq!(open_state.state_since_ms, world.world_time_ms);
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Open
    );
    let quote = sku_quote(world, &stack_sku, Some(&profile)).expect("quote");
    assert_eq!(quote.stock_units, 10);
    assert_eq!(quote.intake_state, IntakeState::Open);
    assert!(quote.buyback_cents.is_some());
    let availability = world.vault_buyback_availability(&profile, &stack_sku);
    assert!(availability.available, "{availability:?}");
    let preview = world
        .preview_buyback(&profile, &one_back)
        .expect("reopened state accepts buyback preview");
    assert!(preview.total_cents > 0);
}

#[test]
#[allow(clippy::too_many_lines)]
fn legacy_virtual_stack_sold_units_derived_once_on_hydration() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(755);
    let stack_sku = fixture.stack_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let high_book = pb_book(vec![pb_live(&stack_name, 501, 1_000)]);
    let low_book = pb_book(vec![pb_unavailable(&stack_name)]);
    fixture
        .world
        .apply_pricebook(&high_book, &"a".repeat(64))
        .expect("apply high tier");
    let profile = funded_profile(&mut fixture.world, "Legacy Sold Units Trader");
    let _ = checkout_stack(&mut fixture.world, &profile, &stack_sku, 3);
    assert_eq!(fixture.world.vault_stock_units(&stack_sku), 5);
    assert_eq!(
        fixture.world.vault.skus[&stack_sku].virtual_sold_units,
        Some(3)
    );
    let mut snapshot = fixture
        .world
        .to_snapshot_value()
        .expect("snapshot with sold units");
    let state_object = snapshot["vault"]["skus"][&stack_sku]
        .as_object_mut()
        .expect("stack vault state object");
    assert_eq!(
        state_object.remove("virtual_sold_units"),
        Some(serde_json::Value::from(3))
    );
    let mut decoded = World::from_snapshot_value(snapshot).expect("decode legacy snapshot");
    assert_eq!(decoded.vault.skus[&stack_sku].virtual_sold_units, None);
    decoded
        .hydrate_loaded_snapshot(&fixture.catalog, &fixture.content)
        .expect("hydrate legacy snapshot");
    assert_eq!(
        decoded.vault.skus[&stack_sku].virtual_sold_units,
        Some(3),
        "legacy snapshot derives cumulative sold units once from stock/baseline"
    );
    let first_hydration = decoded.clone();
    decoded
        .hydrate_loaded_snapshot(&fixture.catalog, &fixture.content)
        .expect("hydrate again");
    assert_eq!(
        decoded, first_hydration,
        "sold-unit derivation is idempotent on repeat hydration"
    );
    assert_eq!(
        decoded.to_snapshot_value().expect("reserialize")["vault"]["skus"][&stack_sku]["virtual_sold_units"],
        3
    );
    decoded
        .apply_pricebook(&low_book, &"b".repeat(64))
        .expect("shrink hydrated legacy world");
    assert_eq!(decoded.vault_stock_units(&stack_sku), 0);
    decoded
        .apply_pricebook(&high_book, &"c".repeat(64))
        .expect("grow hydrated legacy world");
    assert_eq!(
        decoded.vault_stock_units(&stack_sku),
        5,
        "derived sold units survive shrink/grow without reissuing stock"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_unrelated_apply_preserves_guarded_limited_intake_state() {
    // Reserve-warning Limited state.
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(756);
    let stack_sku = fixture.stack_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let high_book = pb_book(vec![pb_live(&stack_name, 501, 1_000)]);
    fixture
        .world
        .apply_pricebook(&high_book, &"1".repeat(64))
        .expect("apply high tier");
    let world = &mut fixture.world;
    world.vault.house.treasury.reserve_cents = 8_000_000;
    let _ = world.refresh_vault_intake_sku(&stack_sku, world.world_time_ms);
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Limited
    );
    let before_quote = sku_quote(world, &stack_sku, None).expect("limited quote");
    assert_eq!(before_quote.intake_state, IntakeState::Limited);
    assert!(before_quote.tier_multiplier_bps < 10_000);
    let since = world.vault.skus[&stack_sku].state_since_ms;
    let unrelated = pb_book(vec![pb_live(&stack_name, 501, 1_001)]);
    world
        .apply_pricebook(&unrelated, &"2".repeat(64))
        .expect("apply unrelated artifact");
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Limited,
        "reserve-warning Limited state must not be upgraded by an unrelated apply"
    );
    let after_quote = sku_quote(world, &stack_sku, None).expect("limited quote");
    assert_eq!(
        after_quote.tier_multiplier_bps,
        before_quote.tier_multiplier_bps
    );
    assert_eq!(world.vault.skus[&stack_sku].state_since_ms, since);

    // Category near-cap Limited state.
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(757);
    let stack_sku = fixture.stack_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    fixture
        .world
        .apply_pricebook(&high_book, &"3".repeat(64))
        .expect("apply high tier");
    let world = &mut fixture.world;
    let units = world.vault_category_cap_status("stickers").units;
    assert!(units > 0);
    let sticker_skus = u64::try_from(
        fixture
            .catalog
            .skus
            .iter()
            .filter(|sku| sku.category == "stickers")
            .count(),
    )
    .expect("sticker sku count");
    let target = units.saturating_add((units / 100).max(1));
    let configured =
        (target.saturating_mul(82) + sticker_skus.saturating_sub(1)) / sticker_skus.max(1);
    if let Some(cap) = world.rules.vault.intake.category_caps.get_mut("stickers") {
        cap.max_units = configured.max(1);
    }
    let status = world.vault_category_cap_status("stickers");
    assert!(status.near_cap && !status.at_cap, "{status:?}");
    let _ = world.refresh_vault_intake_sku(&stack_sku, world.world_time_ms);
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Limited,
        "near-cap category must make the state Limited"
    );
    let before_quote = sku_quote(world, &stack_sku, None).expect("limited quote");
    assert_eq!(before_quote.intake_state, IntakeState::Limited);
    assert!(before_quote.tier_multiplier_bps < 10_000);
    let since = world.vault.skus[&stack_sku].state_since_ms;
    let unrelated = pb_book(vec![pb_live(&stack_name, 501, 1_001)]);
    world
        .apply_pricebook(&unrelated, &"4".repeat(64))
        .expect("apply unrelated artifact");
    assert_eq!(
        world.vault_effective_intake_state(&stack_sku),
        IntakeState::Limited,
        "near-cap Limited state must not be upgraded by an unrelated apply"
    );
    let after_quote = sku_quote(world, &stack_sku, None).expect("limited quote");
    assert_eq!(
        after_quote.tier_multiplier_bps,
        before_quote.tier_multiplier_bps
    );
    assert_eq!(world.vault.skus[&stack_sku].state_since_ms, since);
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_supply_tiers_keep_default_caps_headroom() {
    let mut fixture = synthetic_virtual_fixture(746);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let unique_name = sku_market_hash_name(&fixture.catalog, &unique_sku);
    fixture
        .world
        .apply_pricebook(
            &pb_book(vec![
                pb_unavailable(&stack_name),
                pb_unavailable(&unique_name),
            ]),
            &"d".repeat(64),
        )
        .expect("apply finite tier book");
    let world = &fixture.world;
    assert_eq!(
        world.vault_stock_units(&stack_sku),
        0,
        "tier-0 finite stock is zero"
    );
    assert_eq!(
        world.vault_stock_units(&unique_sku),
        0,
        "tier-0 finite stock is zero"
    );
    assert_eq!(
        world.vault_target_units_micro(&stack_sku),
        1_000_000,
        "tier-0 target is one unit"
    );
    assert_eq!(world.vault_soft_cap_units(&stack_sku), 1);
    assert_eq!(world.vault_hard_cap_units(&stack_sku), 2);
    let statuses = world.vault_all_category_statuses();
    assert!(!statuses.is_empty());
    assert!(
        statuses.values().all(|status| !status.at_cap),
        "PriceBook supply tiers must keep default virtual categories below cap: {statuses:?}"
    );
    assert!(
        statuses
            .values()
            .all(|status| status.max_units > status.units),
        "every category keeps unit headroom"
    );
    for category in ["stickers", "rifles"] {
        assert!(
            world.vault_category_supply_headroom_units(category, 100) > 0,
            "{category} keeps supply headroom"
        );
    }
    let quote = sku_quote(world, &stack_sku, None).expect("quote");
    assert!(quote.sale_cents > 0 && quote.stock_units == 0);
}

#[test]
fn pricebook_reconcile_does_not_resurrect_discontinued_container() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps_named_cases(790);
    let world = &mut fixture.world;
    let event = world
        .trigger_event_template("evt_case_discontinued", "test", T0)
        .expect("case discontinued");
    assert_eq!(event.targets.len(), 1);
    let sku = event.targets[0].clone();
    let fallback_baseline = world
        .vault_virtual_base_stock_for(&sku)
        .expect("fallback baseline");
    assert!(fallback_baseline <= 60);
    assert!(world.vault_discontinued_supply(&sku));
    assert_eq!(world.vault_stock_units(&sku), 0);
    assert_eq!(world.vault_purchasable_stock_units(&sku), 0);
    assert_eq!(world.vault_concrete_house_qty(&sku), 0);

    let name = sku_market_hash_name(&fixture.catalog, &sku);
    // Abundant (<$1 uncapped) baseline is 80, above the unmapped fallback
    // baseline range (10..=60); an old reconcile would resurrect 80-old units.
    let high_book = pb_book(vec![pb_live(&name, 501, 50)]);
    world
        .apply_pricebook(&high_book, &"f".repeat(64))
        .expect("apply raised baseline PriceBook");
    assert!(
        world.applied_supply_tier(&sku) == Some(SupplyTier::Abundant),
        "regression needs a higher baseline tier after rotation"
    );
    assert_eq!(
        world.vault_virtual_base_stock_for(&sku),
        Some(80),
        "raised baseline must exceed the old fallback baseline"
    );
    assert!(world.vault_discontinued_supply(&sku));
    assert_eq!(
        world.vault_stock_units(&sku),
        0,
        "discontinued container must not resurrect after PriceBook reconcile"
    );
    assert_eq!(world.vault_purchasable_stock_units(&sku), 0);
    assert_eq!(world.vault_concrete_house_qty(&sku), 0);
    assert_eq!(
        world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == HOUSE_RETAIL_ACTOR
                && stack.sku == sku
                && stack.qty > 0)
            .count(),
        0,
        "reconcile must not materialize house supply for a discontinued SKU"
    );
    assert_eq!(
        sku_quote(world, &sku, None)
            .expect("discontinued quote")
            .stock_units,
        0
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_finite_tier_rejects_boom_and_event_supply_restock() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(747);
    let mut sticker_names = BTreeSet::new();
    let mut sticker_skus = Vec::new();
    for sku in &fixture.catalog.skus {
        if sku.category == "stickers"
            && let Some(name) = &sku.market_hash_name
            && sticker_names.insert(name.clone())
        {
            sticker_skus.push(sku.id.clone());
        }
    }
    assert!(!sticker_names.is_empty());
    let entries: Vec<PriceBookEntry> = sticker_names
        .iter()
        .map(|name| pb_unavailable(name))
        .collect();
    fixture
        .world
        .apply_pricebook(&pb_book(entries), &"e".repeat(64))
        .expect("apply finite stickers");
    for sku in &sticker_skus {
        assert_eq!(
            fixture.world.applied_supply_tier(sku),
            Some(SupplyTier::Finite),
            "sticker {sku} is finite tier 0"
        );
        assert_eq!(fixture.world.vault_stock_units(sku), 0);
    }

    // Boom supply wave: every target is finite tier 0; finalization must not
    // inject any supply even with stock room and relaxed category caps.
    let world = &mut fixture.world;
    let event = world
        .trigger_boom_template("boom_sticker_boom", "test", world.world_time_ms)
        .expect("sticker boom");
    let boom_id = event.boom_id.clone().expect("boom runtime id");
    let targets = world
        .world_events
        .active_booms
        .iter()
        .find(|boom| boom.id == boom_id)
        .map(|boom| boom.targets.clone())
        .expect("active boom targets");
    assert!(!targets.is_empty());
    for sku in &targets {
        if world.vault_supply_tier(sku).is_none() {
            // Unmapped sticker SKUs (no market_hash_name) also simulate finite
            // tier metadata to exercise the event guard on every target.
            world
                .market
                .supply_tiers
                .insert(sku.clone(), SupplyTier::Finite);
        }
        world.vault.stock_units.insert(sku.clone(), 0);
    }
    assert!(targets.iter().all(|sku| world.vault_finite_supply(sku)));
    world.process_booms_tick(event.end_at_ms);
    let record = world
        .world_events
        .boom_history
        .iter()
        .find(|record| record.id == boom_id)
        .expect("boom history record");
    assert_eq!(
        record.supply_injected_qty, 0,
        "finite tier-0 targets must not receive boom supply"
    );
    for sku in &targets {
        assert_eq!(
            world.vault_stock_units(sku),
            0,
            "finite tier-0 target `{sku}` must stay out of stock"
        );
    }

    // Capsule flood event: all cases/capsules are finite tier 0; event must
    // not restock them either.
    let cases_skus: Vec<String> = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "cases_capsules")
        .map(|sku| sku.id.clone())
        .collect();
    assert!(!cases_skus.is_empty());
    for sku in &cases_skus {
        world
            .market
            .supply_tiers
            .insert(sku.clone(), SupplyTier::Finite);
    }
    let before: Vec<u64> = cases_skus
        .iter()
        .map(|sku| world.vault_stock_units(sku))
        .collect();
    let capsule_event = world
        .trigger_event_template("evt_capsule_flood", "test", world.world_time_ms)
        .expect("capsule flood");
    assert_eq!(capsule_event.kind, "capsule_flood");
    assert_eq!(
        capsule_event.effects.supply_injected_qty, 0,
        "finite tier-0 cases must not be restocked by capsule flood"
    );
    for (sku, before_stock) in cases_skus.iter().zip(before) {
        assert_eq!(world.vault_stock_units(sku), before_stock);
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn limited_containers_are_finite_single_unit_guarded_and_stay_listed() {
    let mut fixture = synthetic_virtual_fixture_with_limited_containers(780);
    let world = &mut fixture.world;
    assert!(world.vault_virtual_stock_enabled());
    let limited = ["crate-4729_stack", "crate-5124_highlight_stack"];
    for sku in limited {
        let meta = world.catalog.sku(sku).expect("limited meta").clone();
        assert_eq!(meta.category, "cases_capsules");
        assert!(meta.stackable);
        assert!(world.vault_limited_supply(sku));
        assert!(world.vault_finite_supply(sku));
        assert!(world.vault_finite_or_scarce_supply(sku));
        assert_eq!(world.applied_supply_tier(sku), None);
        assert_eq!(world.vault_stock_units(sku), 1);
        assert_eq!(world.vault_target_units_micro(sku), 2_000_000);
        assert_eq!(world.vault_soft_cap_units(sku), 2);
        assert_eq!(world.vault_hard_cap_units(sku), 4);
        assert!(world.is_sku_tradable(sku));
        assert!(world.is_sku_retail_sellable(sku));
        assert_eq!(world.vault_purchasable_stock_units(sku), 1);
        let quote = sku_quote(world, sku, None).expect("limited container quote");
        assert_eq!(quote.stock_units, 1);
        assert!(quote.sale_cents > 0);
        let book = world
            .indicative_book(sku)
            .expect("indicative book")
            .expect("indicative enabled");
        assert_eq!(book.levels[0].qty, 1, "limited container depth is one unit");
        assert_eq!(book.supply_tier, None, "no persisted listing tier metadata");
        assert!(
            world
                .create_vault_promo(sku, "scheduled", 2_000, 1, T0, T0 + 3_600_000)
                .is_err(),
            "limited containers must not receive promos"
        );
    }
    assert!(
        world
            .vault_clearance_candidates()
            .iter()
            .all(|candidate| !limited.contains(&candidate.sku.as_str()))
    );
    for seed in [0_u64, 1, 730, 999_999] {
        assert_eq!(
            engine::vault::virtual_stock::virtual_base_stock_with_profile(
                seed,
                &fixture.content.config.vault,
                "crate-4729_stack",
                true,
                "cases_capsules",
                123,
                0,
                None,
            ),
            1,
            "limited classification never depends on RNG"
        );
    }

    // Hero campaign generation skips finite/scarce/zero and limited SKUs.
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.next_campaign_serial = 1;
    world.vault.next_promo_serial = 1;
    world.rules.promos.max_concurrent = 64;
    world.rules.promos.hero_min_active = 1;
    world.rules.promos.hero_target_active = 1;
    world.ensure_vault_campaigns();
    for campaign in &world.vault.promo_campaigns {
        for sku in &campaign.featured_skus {
            assert!(
                !world.vault_finite_or_scarce_supply(sku),
                "campaign featured finite/scarce SKU {sku}"
            );
            assert!(world.vault_stock_units(sku) > 0);
        }
    }
    for promo in &world.vault.promos {
        assert!(
            !world.vault_finite_or_scarce_supply(&promo.sku),
            "promo targeted finite/scarce SKU {}",
            promo.sku
        );
        assert!(world.vault_purchasable_stock_units(&promo.sku) > 0);
    }

    // Force a cases/capsules campaign: limited containers are real catalog
    // candidates (tradable/listed) but must never be featured or promoted.
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.next_campaign_serial = 1;
    world.vault.next_promo_serial = 1;
    world
        .world_events
        .content
        .promo_campaigns
        .retain(|template| template.kind == "capsule_case_sale");
    world.rules.promos.max_hero_campaigns = 1;
    world.ensure_vault_campaigns();
    assert!(!world.vault.promo_campaigns.is_empty());
    for campaign in &world.vault.promo_campaigns {
        assert!(!campaign.featured_skus.is_empty());
        for sku in &campaign.featured_skus {
            assert!(!world.vault_limited_supply(sku));
            assert!(!limited.contains(&sku.as_str()));
            assert!(!world.vault_finite_or_scarce_supply(sku));
        }
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn boom_and_capsule_flood_skip_scarce_price_capped_and_limited() {
    // Boom supply wave: scarce, price-capped and limited targets stay untouched
    // while an abundant target still receives a bounded wave.
    let mut fixture = synthetic_virtual_fixture_with_limited_containers(781);
    let world = &mut fixture.world;
    let sticker_skus: Vec<String> = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "stickers")
        .map(|sku| sku.id.clone())
        .collect();
    assert!(sticker_skus.len() >= 3);
    let scarce = sticker_skus[0].clone();
    let capped = sticker_skus[1].clone();
    let abundant = sticker_skus[2].clone();
    let limited = "crate-4729_stack".to_string();
    let event = world
        .trigger_boom_template("boom_sticker_boom", "test", world.world_time_ms)
        .expect("sticker boom");
    let boom_id = event.boom_id.clone().expect("boom runtime id");

    world
        .market
        .supply_tiers
        .insert(scarce.clone(), SupplyTier::Scarce);
    world.vault.stock_units.insert(scarce.clone(), 1);
    assert!(world.vault_finite_or_scarce_supply(&scarce));

    world
        .market
        .seeds
        .get_mut(&capped)
        .expect("capped seed")
        .seed_price_cents = 100_000;
    world
        .market
        .supply_tiers
        .insert(capped.clone(), SupplyTier::Abundant);
    world.vault.stock_units.insert(capped.clone(), 1);
    assert_eq!(world.vault_stock_units(&capped), 1);
    assert!(world.vault_finite_or_scarce_supply(&capped));
    assert!(!world.vault_finite_supply(&capped));

    world
        .market
        .seeds
        .get_mut(&abundant)
        .expect("abundant seed")
        .seed_price_cents = 50;
    world
        .market
        .supply_tiers
        .insert(abundant.clone(), SupplyTier::Abundant);
    world.vault.stock_units.insert(abundant.clone(), 0);
    assert!(!world.vault_finite_or_scarce_supply(&abundant));

    {
        let boom = world
            .world_events
            .active_booms
            .iter_mut()
            .find(|boom| boom.id == boom_id)
            .expect("active boom");
        boom.targets = vec![
            scarce.clone(),
            capped.clone(),
            limited.clone(),
            abundant.clone(),
        ];
        boom.entry_target_units.clear();
    }
    world.process_booms_tick(event.end_at_ms);
    let record = world
        .world_events
        .boom_history
        .iter()
        .find(|record| record.id == boom_id)
        .expect("boom record");
    assert!(
        record.supply_injected_qty > 0,
        "abundant target should receive a bounded supply wave"
    );
    assert_eq!(world.vault_stock_units(&scarce), 1);
    assert_eq!(world.vault_stock_units(&capped), 1);
    assert_eq!(world.vault_stock_units(&limited), 1);
    assert!(
        world.vault_stock_units(&abundant) > 0,
        "abundant target receives boom supply"
    );
    assert!(
        world.vault_stock_units(&abundant)
            <= world.vault_hard_cap_units(&abundant).saturating_sub(1)
    );

    // Capsule flood: scarce and limited containers are skipped entirely.
    let mut fixture = synthetic_virtual_fixture_with_limited_containers(782);
    let world = &mut fixture.world;
    let case_skus: Vec<String> = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "cases_capsules" && sku.stackable)
        .map(|sku| sku.id.clone())
        .collect();
    assert!(case_skus.len() > 2);
    assert!(case_skus.iter().any(|sku| world.vault_limited_supply(sku)));
    for sku in &case_skus {
        if !world.vault_limited_supply(sku) {
            world
                .market
                .supply_tiers
                .insert(sku.clone(), SupplyTier::Scarce);
        }
    }
    let before: Vec<(String, u64)> = case_skus
        .iter()
        .map(|sku| (sku.clone(), world.vault_stock_units(sku)))
        .collect();
    let scarce_event = world
        .trigger_event_template("evt_capsule_flood", "test-scarce", world.world_time_ms)
        .expect("capsule flood scarce");
    assert_eq!(scarce_event.kind, "capsule_flood");
    assert_eq!(
        scarce_event.effects.supply_injected_qty, 0,
        "scarce and limited containers must not be flooded"
    );
    for (sku, stock) in &before {
        assert_eq!(world.vault_stock_units(sku), *stock, "{sku} changed");
    }

    // Abundant but hard-capped containers are skipped; others receive
    // bounded injection staying strictly below their hard cap.
    for sku in &case_skus {
        if world.vault_limited_supply(sku) {
            continue;
        }
        world
            .market
            .seeds
            .get_mut(sku)
            .expect("case seed")
            .seed_price_cents = 50;
        world
            .market
            .supply_tiers
            .insert(sku.clone(), SupplyTier::Abundant);
        world.vault.stock_units.insert(sku.clone(), 0);
    }
    let event = world
        .trigger_event_template(
            "evt_capsule_flood",
            "test-abundant",
            world.world_time_ms + 1_000,
        )
        .expect("capsule flood abundant");
    assert!(event.effects.supply_injected_qty > 0);
    for sku in &event.targets {
        assert!(world.vault_stock_units(sku) <= world.vault_hard_cap_units(sku).saturating_sub(1));
        assert!(!world.vault_finite_or_scarce_supply(sku));
    }
    let mut hard_capped_skus: Vec<(String, u64)> = Vec::new();
    for sku in &case_skus {
        if world.vault_limited_supply(sku) {
            continue;
        }
        let hard = world.vault_hard_cap_units(sku);
        let near = hard.saturating_sub(1);
        world.vault.stock_units.insert(sku.clone(), near);
        hard_capped_skus.push((sku.clone(), near));
    }
    let event = world
        .trigger_event_template(
            "evt_capsule_flood",
            "test-hard-cap",
            world.world_time_ms + 2_000,
        )
        .expect("capsule flood hard capped");
    assert_eq!(
        event.effects.supply_injected_qty, 0,
        "capsule flood must respect hard cap headroom"
    );
    for (sku, stock) in hard_capped_skus {
        assert_eq!(world.vault_stock_units(&sku), stock);
    }
}

#[test]
fn virtual_create_promo_rejects_finite_and_zero_stock() {
    let mut fixture = synthetic_virtual_fixture_with_limited_containers(783);
    let world = &mut fixture.world;
    let limited = "crate-4729_stack";
    assert!(world.vault_finite_supply(limited));
    assert!(
        world
            .create_vault_promo(limited, "scheduled", 2_000, 1, T0, T0 + 3_600_000)
            .is_err()
    );
    let finite_sku = fixture.stack_sku.clone();
    world
        .market
        .supply_tiers
        .insert(finite_sku.clone(), SupplyTier::Finite);
    assert_eq!(world.vault_stock_units(&finite_sku), 0);
    assert!(world.vault_finite_supply(&finite_sku));
    assert!(
        world
            .create_vault_promo(&finite_sku, "scheduled", 2_000, 1, T0, T0 + 3_600_000)
            .is_err()
    );
    let scarce_sku = fixture.stack_sku.clone();
    world
        .market
        .supply_tiers
        .insert(scarce_sku.clone(), SupplyTier::Scarce);
    assert!(world.vault_stock_units(&scarce_sku) > 0);
    assert!(
        world
            .create_vault_promo(&scarce_sku, "scheduled", 2_000, 1, T0, T0 + 3_600_000)
            .is_ok(),
        "scarce SKU with purchasable stock may still be promoted"
    );
}

#[test]
fn virtual_create_promo_rejects_zero_purchasable_stock_with_positive_tracked_stock() {
    let mut fixture = synthetic_virtual_fixture_with_limited_containers(785);
    let world = &mut fixture.world;
    let sku = fixture.stack_sku.clone();
    let stock = world.vault_stock_units(&sku);
    assert!(stock > 0);
    assert!(
        !world.vault_finite_supply(&sku),
        "fixture needs a non-finite SKU with positive tracked stock"
    );
    // Materialize a locked concrete house stack covering the tracked stock so
    // the effective purchasable units drop to zero even though tracked stock
    // and finite status remain unchanged.
    world
        .mint_stack(
            HOUSE_RETAIL_ACTOR,
            &sku,
            stock,
            100,
            "test_locked_stock",
            Some(T0 + 86_400_000),
            Some(LockKind::Purchase),
        )
        .expect("locked house stack");
    assert!(world.vault_stock_units(&sku) > 0);
    assert_eq!(world.vault_purchasable_stock_units(&sku), 0);
    let err = world
        .create_vault_promo(&sku, "scheduled", 2_000, 1, T0, T0 + 3_600_000)
        .expect_err("zero purchasable stock must reject promo creation");
    assert!(
        err.to_string().contains("purchasable stock"),
        "unexpected error: {err:?}"
    );
}

#[test]
fn virtual_event_promos_skip_finite_scarce_and_limited_skus() {
    let mut fixture = synthetic_virtual_fixture_with_limited_containers(784);
    let world = &mut fixture.world;
    for sku in fixture.catalog.skus.iter().filter(|sku| {
        matches!(
            sku.category.as_str(),
            "stickers" | "cases_capsules" | "rifles"
        )
    }) {
        world
            .market
            .supply_tiers
            .insert(sku.id.clone(), SupplyTier::Finite);
    }
    let flash = world
        .trigger_event_template("evt_vault_flash_sale", "test", world.world_time_ms)
        .expect("vault flash sale");
    assert!(
        flash.effects.promo_ids.is_empty(),
        "finite/limited candidates must not receive flash-sale promos"
    );
    assert!(flash.targets.is_empty());
    let clearance = world
        .trigger_event_template("evt_vault_clearance", "test", world.world_time_ms)
        .expect("vault clearance");
    assert!(
        clearance.effects.promo_ids.is_empty(),
        "finite/limited candidates must not receive clearance promos"
    );
    assert!(clearance.targets.is_empty());
}

#[test]
fn concrete_hidden_stock_excluded_from_virtual_caps_while_denominator_is_full_catalog() {
    let data_dir = repository_data_dir();
    let catalog_text =
        std::fs::read_to_string(data_dir.join("catalog.json")).expect("read full catalog");
    let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
    let (_, content) = common::load_catalog_and_content(&data_dir);
    let mut world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("full catalog world initializes");
    assert!(world.vault_virtual_stock_enabled());
    let sticker_skus = catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "stickers")
        .count();
    assert_eq!(sticker_skus, 11_927);
    let souvenir = catalog
        .skus
        .iter()
        .find(|sku| sku.tags.iter().any(|tag| tag == "souvenir_only"))
        .expect("souvenir-only sticker SKU");
    let collectible = catalog
        .skus
        .iter()
        .find(|sku| sku.category == "collectibles")
        .expect("collectible SKU");
    let key = catalog
        .skus
        .iter()
        .find(|sku| sku.category == "keys")
        .expect("key SKU");
    let baseline = world.vault_all_category_statuses();
    let stickers_before = baseline["stickers"].clone();
    let collectibles_before = baseline["collectibles"].clone();
    let keys_before = baseline["keys"].clone();
    assert_eq!(
        stickers_before.max_units, 727_256,
        "sticker unit cap scales by the full 11,927-SKU catalog denominator / 82 curated baseline: 5,000 * 11,927 / 82"
    );
    assert_eq!(world.vault_stock_units(&souvenir.id), 0);
    assert_eq!(world.vault_stock_units(&collectible.id), 0);

    // Materialized concrete stock overrides on hidden SKUs must not contribute
    // to units/FVM, while category cap scaling keeps the full catalog count.
    world.vault.stock_units.insert(souvenir.id.clone(), 123_456);
    world
        .vault
        .stock_units
        .insert(collectible.id.clone(), 654_321);
    let after_hidden = world.vault_all_category_statuses();
    assert_eq!(after_hidden["stickers"].units, stickers_before.units);
    assert_eq!(
        after_hidden["stickers"].fvm_cents,
        stickers_before.fvm_cents
    );
    assert_eq!(
        after_hidden["stickers"].max_units, stickers_before.max_units,
        "hidden stock exclusion must not change the catalog SKU denominator"
    );
    assert_eq!(after_hidden["collectibles"].units, 0);
    assert_eq!(after_hidden["collectibles"].fvm_cents, 0);
    assert_eq!(
        after_hidden["collectibles"].max_units,
        collectibles_before.max_units
    );
    let sticker_cap = world.vault_category_cap_status("stickers");
    assert_eq!(sticker_cap.units, stickers_before.units);
    assert_eq!(sticker_cap.fvm_cents, stickers_before.fvm_cents);
    assert_eq!(sticker_cap.max_units, stickers_before.max_units);
    assert_eq!(world.vault_category_cap_status("collectibles").units, 0);

    // Keys stay retail-sellable and remain counted in category caps.
    let key_stock = world.vault_stock_units(&key.id);
    world
        .vault
        .stock_units
        .insert(key.id.clone(), key_stock.saturating_add(5));
    let after_key = world.vault_all_category_statuses();
    assert_eq!(
        after_key["keys"].units,
        keys_before.units.saturating_add(5),
        "keys stay counted in category caps"
    );
}

#[test]
fn full_catalog_virtual_stock_smoke() {
    let data_dir = repository_data_dir();
    let catalog_text =
        std::fs::read_to_string(data_dir.join("catalog.json")).expect("read full catalog");
    let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
    assert_eq!(catalog.base_items.len(), 17_969);
    assert_eq!(catalog.skus.len(), 38_330);
    assert_eq!(catalog.containers.len(), 473);
    assert_eq!(catalog.categories.len(), 17);
    assert_eq!(catalog.collections.len(), 110);
    let (_, content) = common::load_catalog_and_content(&data_dir);
    let started = Instant::now();
    let mut world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("full catalog world initializes");
    let init_ms = started.elapsed().as_millis();
    assert!(world.vault_virtual_stock_enabled());
    assert!(world.vault.skus.len() < 128, "sparse vault states");
    assert!(
        world.vault.stock_units.len() < 128,
        "sparse stock overrides"
    );
    assert!(
        !world
            .inventory
            .instances
            .values()
            .any(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR)
    );
    let statuses = world.vault_all_category_statuses();
    assert_eq!(statuses.len(), 17);
    assert!(
        statuses.values().all(|status| !status.at_cap),
        "full-catalog caps need headroom: {statuses:?}"
    );
    assert!(
        statuses
            .values()
            .all(|status| status.max_units > status.units)
    );
    let stickers_status = &statuses["stickers"];
    assert!(
        !stickers_status.at_cap,
        "sticker stock must stay below category caps: {stickers_status:?}"
    );
    assert_ne!(stickers_status.state, IntakeState::Full);
    assert_eq!(stickers_status.max_units, 727_256);
    assert_eq!(stickers_status.max_share_house_bps, 8_000);
    let unmapped_stickers: Vec<_> = catalog
        .skus
        .iter()
        .filter(|sku| {
            sku.category == "stickers"
                && sku.market_hash_name.is_none()
                && world.is_sku_retail_sellable(&sku.id)
        })
        .collect();
    assert!(
        !unmapped_stickers.is_empty(),
        "full catalog has unmapped stickers"
    );
    for sku in &unmapped_stickers {
        assert_eq!(world.applied_supply_tier(&sku.id), None);
        let base = world
            .vault_virtual_base_stock_for(&sku.id)
            .expect("sellable sticker baseline");
        assert!(
            (1..=60).contains(&base),
            "unmapped sticker fallback stock {base} out of [1, 60]"
        );
        let target = i64::try_from(base + 1)
            .expect("target fits")
            .saturating_mul(1_000_000);
        assert_eq!(world.vault_stock_units(&sku.id), base);
        assert_eq!(world.vault_target_units_micro(&sku.id), target);
        assert_eq!(
            world.vault_effective_sku_state(&sku.id).target_units_micro,
            target
        );
        assert_eq!(
            world.vault_effective_intake_state(&sku.id),
            IntakeState::Open,
            "unmapped sticker {} must not be Full",
            sku.id
        );
    }
    let vanilla = catalog
        .skus
        .iter()
        .find(|sku| !sku.stackable && sku.wear.is_none())
        .expect("vanilla unique SKU");
    let vanilla_offers = world.vault_available_offer_instances(&vanilla.id);
    assert!(!vanilla_offers.is_empty());
    assert!(vanilla_offers.iter().all(|offer| offer.wear.is_none()));
    let vanilla_quote = sku_quote(&world, &vanilla.id, None).expect("vanilla quote");
    assert!(vanilla_quote.sale_cents > 0 && vanilla_quote.stock_units > 0);
    let equipment = catalog
        .skus
        .iter()
        .find(|sku| sku.category == "equipment")
        .expect("equipment SKU");
    assert!(
        !world
            .vault_available_offer_instances(&equipment.id)
            .is_empty()
    );
    let equipment_quote = sku_quote(&world, &equipment.id, None).expect("equipment quote");
    assert!(equipment_quote.sale_cents > 0 && equipment_quote.stock_units > 0);
    let encoded =
        serde_json::to_vec(&world.to_snapshot_value().expect("snapshot")).expect("encode snapshot");
    eprintln!(
        "full_catalog smoke: init_ms={init_ms} snapshot_bytes={} vault_skus={} stock_overrides={}",
        encoded.len(),
        world.vault.skus.len(),
        world.vault.stock_units.len()
    );
    assert!(
        encoded.len() < 32 * 1024 * 1024,
        "snapshot must stay below 32 MB, got {}",
        encoded.len()
    );
    // A profile and checkout still work on the full catalog.
    let profile = funded_profile(&mut world, "Full Smoke Trader");
    let stack_sku = ready_stackable_sku(&world, &catalog);
    let stack_before = world.vault_stock_units(&stack_sku);
    let _ = checkout_stack(&mut world, &profile, &stack_sku, 1);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_before - 1);
    // Sticker buyback stays accepted and visibly adds stock without marking
    // the category Full.
    let sticker_sku = unmapped_stickers[0].id.clone();
    world
        .mint_stack(&profile, &sticker_sku, 1, 100, "test_owned", None, None)
        .expect("player sticker stack");
    let sticker_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(sticker_sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let sticker_availability = world.vault_buyback_availability(&profile, &sticker_sku);
    assert!(
        sticker_availability.available,
        "sticker buyback should be available: {sticker_availability:?}"
    );
    let sticker_units_before = world.vault_category_cap_status("stickers").units;
    let sticker_stock_before = world.vault_stock_units(&sticker_sku);
    let sticker_preview = world
        .preview_buyback(&profile, &sticker_request)
        .expect("sticker buyback preview");
    assert!(sticker_preview.total_cents > 0);
    let sticker_sold = world
        .execute_buyback(&profile, &sticker_request, world.world_time_ms)
        .expect("sticker buyback executes");
    assert_eq!(sticker_sold.sold_stacks.len(), 1);
    assert_eq!(
        world.vault_stock_units(&sticker_sku),
        sticker_stock_before + 1
    );
    assert_eq!(
        world.vault_category_cap_status("stickers").units,
        sticker_units_before + 1
    );
    assert_ne!(world.vault_category_state("stickers"), IntakeState::Full);
}

#[test]
fn sticker_category_fallback_target_and_callers_stay_consistent() {
    let mut fixture = synthetic_virtual_fixture(770);
    let sku = fixture.stack_sku.clone();
    let meta = fixture.catalog.sku(&sku).expect("sticker meta").clone();
    assert_eq!(meta.category, "stickers");
    let world = &mut fixture.world;
    assert_eq!(world.applied_supply_tier(&sku), None);
    let base = world.vault_virtual_base_stock_for(&sku).expect("base");
    assert!(
        (10..=60).contains(&base),
        "fallback sticker base {base} outside [10, 60]"
    );
    let target = i64::try_from(base + 1)
        .expect("target fits")
        .saturating_mul(1_000_000);
    assert_eq!(world.vault_stock_units(&sku), base);
    assert_eq!(world.vault_target_units_micro(&sku), target);
    let state = world.vault_effective_sku_state(&sku);
    assert_eq!(state.target_units_micro, target);
    assert_eq!(state.intake_state, IntakeState::Open);
    assert_eq!(world.vault_effective_intake_state(&sku), IntakeState::Open);
    assert_eq!(world.desired_vault_target_micro(&sku), target);
    let soft =
        u64::try_from((engine::valuation::mul_div_sat(target, 13_000, 10_000) / 1_000_000).max(1))
            .expect("soft cap");
    let hard =
        u64::try_from((engine::valuation::mul_div_sat(target, 20_000, 10_000) / 1_000_000).max(1))
            .expect("hard cap");
    assert_eq!(world.vault_soft_cap_units(&sku), soft);
    assert_eq!(world.vault_hard_cap_units(&sku), hard);
    assert!(base < hard, "fallback stock must stay below hard cap");
    let book = world.indicative_book(&sku).expect("book").expect("enabled");
    assert_eq!(
        book.levels[0].qty, base,
        "indicative fallback uses the shared effective baseline"
    );

    let sticker_status = world.vault_category_cap_status("stickers");
    assert_eq!(sticker_status.max_share_house_bps, 8_000);
    assert!(!sticker_status.at_cap);
    assert_ne!(sticker_status.state, IntakeState::Full);

    // Mapped sticker tiers use the deeper sticker table and target base + 1.
    world
        .market
        .supply_tiers
        .insert(sku.clone(), SupplyTier::Abundant);
    let price = world.market.seeds[&sku].seed_price_cents;
    let abundant_expected = SupplyTier::Abundant.effective_base_units(true, "stickers", price, 0);
    assert_eq!(abundant_expected, 400);
    assert_eq!(world.vault_stock_units(&sku), abundant_expected);
    assert_eq!(
        world.vault_target_units_micro(&sku),
        i64::try_from(abundant_expected + 1)
            .expect("target fits")
            .saturating_mul(1_000_000)
    );
    assert_eq!(
        world
            .indicative_book(&sku)
            .expect("book")
            .expect("enabled")
            .levels[0]
            .qty,
        abundant_expected
    );
}

#[test]
fn sticker_category_fallback_baselines_stay_open_and_accept_buyback() {
    let mut fixture = synthetic_virtual_fixture(771);
    let profile = funded_profile(&mut fixture.world, "Sticker Baseline Trader");
    let world = &mut fixture.world;
    let sticker_catalog: Vec<_> = fixture
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "stickers" && world.is_sku_retail_sellable(&sku.id))
        .collect();
    assert!(sticker_catalog.len() > 1_000, "synthetic sticker catalog");
    for sku in &sticker_catalog {
        let base = world
            .vault_virtual_base_stock_for(&sku.id)
            .expect("sellable sticker base");
        assert!(
            (1..=60).contains(&base),
            "sticker {} fallback stock {base} outside [1, 60]",
            sku.id
        );
        let target = i64::try_from(base + 1)
            .expect("target fits")
            .saturating_mul(1_000_000);
        assert_eq!(
            world.vault_target_units_micro(&sku.id),
            target,
            "sticker {} fallback target must be baseline + 1",
            sku.id
        );
        let state = world.vault_effective_intake_state(&sku.id);
        assert_ne!(
            state,
            IntakeState::Full,
            "unmapped sticker {} must not start Full",
            sku.id
        );
    }
    let sku = fixture.stack_sku.clone();
    let status_before = world.vault_category_cap_status("stickers");
    assert_ne!(status_before.state, IntakeState::Full);
    assert!(!status_before.at_cap);
    world
        .mint_stack(&profile, &sku, 2, 200, "test_owned", None, None)
        .expect("player sticker stack");
    let availability = world.vault_buyback_availability(&profile, &sku);
    assert!(availability.available, "{availability:?}");
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(2),
            stack_id: None,
        }],
    };
    let preview = world.preview_buyback(&profile, &request).expect("preview");
    assert!(preview.total_cents > 0);
    let stock_before = world.vault_stock_units(&sku);
    world
        .execute_buyback(&profile, &request, world.world_time_ms)
        .expect("sticker buyback executes");
    assert_eq!(world.vault_stock_units(&sku), stock_before + 2);
    assert_eq!(
        world.vault_category_cap_status("stickers").units,
        status_before.units + 2
    );
    assert_ne!(world.vault_category_state("stickers"), IntakeState::Full);
}

#[test]
fn curated_seed_stickers_use_category_aware_stock_and_target() {
    let (world, catalog) = common::market_world(T0);
    let stickers: Vec<_> = catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "stickers" && world.is_sku_retail_sellable(&sku.id))
        .collect();
    assert!(!stickers.is_empty());
    for sku in &stickers {
        let baseline = world
            .vault_virtual_base_stock_for(&sku.id)
            .expect("curated sticker fallback baseline");
        assert!(
            (1..=60).contains(&baseline),
            "curated sticker {} baseline {baseline} outside [1, 60]",
            sku.id
        );
        let stock = world.vault_stock_units(&sku.id);
        assert!(
            (1..=60).contains(&stock),
            "curated sticker {} stock {stock} outside [1, 60]",
            sku.id
        );
        assert!(
            stock >= baseline,
            "campaign restocking may top up curated stock above fallback baseline"
        );
        let target = i64::try_from(baseline + 1)
            .expect("target fits")
            .saturating_mul(1_000_000);
        assert_eq!(world.vault_target_units_micro(&sku.id), target);
        assert_eq!(world.desired_vault_target_micro(&sku.id), target);
        assert_eq!(
            world.vault_effective_intake_state(&sku.id),
            IntakeState::Open
        );
    }
    let status = world.vault_category_cap_status("stickers");
    assert!(!status.at_cap);
    assert_ne!(status.state, IntakeState::Full);
}

#[test]
#[ignore = "manual exhaustive full-catalog verification; run with --ignored"]
fn full_catalog_virtual_stock_manual_verification() {
    let full_path = repository_data_dir().join("catalog.json");
    let catalog_text = std::fs::read_to_string(&full_path).expect("full catalog fixture");
    let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
    let (_, content) = common::load_catalog_and_content(&repository_data_dir());
    let started = Instant::now();
    let mut world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("full catalog world initializes");
    let init_ms = started.elapsed().as_millis();
    assert!(catalog.skus.len() >= 38_000, "full catalog SKU count");
    assert!(world.vault_virtual_stock_enabled());
    assert!(
        world.vault.skus.len() < 128,
        "sparse per-SKU vault state at init: {}",
        world.vault.skus.len()
    );
    assert!(
        world.vault.stock_units.len() < 128,
        "sparse stock overrides at init: {}",
        world.vault.stock_units.len()
    );
    assert!(
        !world
            .inventory
            .instances
            .values()
            .any(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR)
    );
    assert!(
        !world
            .inventory
            .stacks
            .values()
            .any(|stack| stack.owner_id == HOUSE_RETAIL_ACTOR)
    );
    let statuses = world.vault_all_category_statuses();
    assert!(
        !statuses
            .values()
            .all(|status| status.at_cap || status.state == IntakeState::Full),
        "full-catalog default config must not start every category FULL/at-cap"
    );
    assert!(
        statuses.values().all(|status| !status.at_cap),
        "full-catalog default caps should leave category headroom: {statuses:?}"
    );
    assert!(
        statuses
            .values()
            .all(|status| status.max_units > status.units),
        "full-catalog default caps leave unit headroom"
    );
    assert!(
        world.vault_category_supply_headroom_units("stickers", 100) > 0,
        "default full-catalog stickers category has supply room"
    );
    let mut missing_stock = 0usize;
    let mut missing_offers = 0usize;
    let mut vanilla_count = 0usize;
    let mut equipment_count = 0usize;
    let mut equipment_sku = None;
    let mut vanilla_sku = None;
    for sku in &catalog.skus {
        if world.vault_stock_units(&sku.id) == 0 {
            missing_stock += 1;
        }
        if sku.category == "equipment" || sku.category == "Equipment" {
            equipment_count += 1;
            equipment_sku.get_or_insert_with(|| sku.id.clone());
        }
        if !sku.stackable {
            let offers = world.vault_available_offer_instances(&sku.id);
            if offers.is_empty() {
                missing_offers += 1;
            } else if offers.iter().any(|offer| offer.wear.is_none()) {
                vanilla_count += 1;
                vanilla_sku.get_or_insert_with(|| sku.id.clone());
            }
        }
    }
    assert_eq!(missing_stock, 0, "every SKU has virtual stock");
    assert_eq!(
        missing_offers, 0,
        "every unique SKU has concrete virtual offers"
    );
    assert!(vanilla_count > 0, "optional-wear vanilla uniques covered");
    assert!(equipment_count > 0, "Equipment category covered");
    for sku in [equipment_sku, vanilla_sku].into_iter().flatten() {
        let quote = sku_quote(&world, &sku, None).expect("edge SKU quote");
        assert!(quote.sale_cents > 0 && quote.stock_units > 0);
    }
    let snapshot_value = world.to_snapshot_value().expect("snapshot");
    let encoded = serde_json::to_vec(&snapshot_value).expect("encode snapshot");
    eprintln!(
        "full_catalog perf: init_ms={init_ms} snapshot_bytes={} vault_skus={} stock_overrides={} vanilla_uniques={} equipment_skus={}",
        encoded.len(),
        world.vault.skus.len(),
        world.vault.stock_units.len(),
        vanilla_count,
        equipment_count,
    );
    assert!(encoded.len() < 32 * 1024 * 1024, "snapshot under 32 MB");
    let profile = funded_profile(&mut world, "Full Catalog Tester");
    let stack_sku = ready_stackable_sku(&world, &catalog);
    let stack_before = world.vault_stock_units(&stack_sku);
    let unique_sku = catalog
        .skus
        .iter()
        .find(|sku| !sku.stackable && !world.vault_available_offer_instances(&sku.id).is_empty())
        .map(|sku| sku.id.clone())
        .expect("full catalog unique SKU");
    let unique_before = world.vault_stock_units(&unique_sku);
    let offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let offer_quote = instance_quote(&world, &offer, Some(&profile)).expect("offer quote");
    let offer_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(offer_quote.sale_cents),
        }],
        expected_total_cents: Some(offer_quote.sale_cents),
        accept_changed: false,
    };
    let bought = world
        .execute_checkout(&profile, &offer_request, world.world_time_ms)
        .expect("full catalog unique checkout");
    assert_eq!(bought.purchased_instances.len(), 1);
    assert_eq!(world.vault_stock_units(&unique_sku), unique_before - 1);
    assert!(world.instance(&bought.purchased_instances[0]).is_some());
    let tick_ms = world.rules.tick_ms.max(1);
    let tick_started = Instant::now();
    let catchup = world.catch_up_offline(world.last_clock_real_ms + tick_ms);
    let tick_ms = tick_started.elapsed().as_millis();
    assert!(catchup.ticks >= 1, "full catalog tick/catch-up ran");
    let _ = checkout_stack(&mut world, &profile, &stack_sku, 1);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_before - 1);
    // Default full-catalog config accepts a normal buyback after init.
    world.world_time_ms =
        world.world_time_ms + i64::try_from(world.rules.purchase_lock_ms).unwrap_or(0) + 1;
    let unique_id = bought.purchased_instances[0].clone();
    let buyback_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(unique_id),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    let availability = world.vault_buyback_availability(&profile, &unique_sku);
    assert!(
        availability.available,
        "full catalog default buyback availability: {availability:?}"
    );
    let buyback_preview = world
        .preview_buyback(&profile, &buyback_request)
        .expect("full catalog buyback preview");
    assert!(buyback_preview.total_cents > 0);
    let sold = world
        .execute_buyback(&profile, &buyback_request, world.world_time_ms)
        .expect("full catalog buyback executes");
    assert_eq!(sold.sold_instances.len(), 1);
    assert_eq!(world.vault_stock_units(&unique_sku), unique_before);
    eprintln!(
        "full_catalog caps: categories={} at_cap={} full={} stickers_units={} stickers_max={}",
        statuses.len(),
        statuses.values().filter(|status| status.at_cap).count(),
        statuses
            .values()
            .filter(|status| status.state == IntakeState::Full)
            .count(),
        world.vault_category_cap_status("stickers").units,
        world.vault_category_cap_status("stickers").max_units,
    );
    let reset_started = Instant::now();
    let reset_world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("full catalog world resets");
    let reset_ms = reset_started.elapsed().as_millis();
    let reset_bytes = serde_json::to_vec(&reset_world.to_snapshot_value().expect("reset snapshot"))
        .expect("encode reset snapshot")
        .len();
    assert!(reset_bytes < 32 * 1024 * 1024);
    assert!(reset_world.vault.stock_units.is_empty());
    eprintln!(
        "full_catalog perf: catchup_tick_ms={tick_ms} tick_count={} concrete_house_stacks={} concrete_house_instances={} reset_ms={reset_ms} reset_snapshot_bytes={reset_bytes}",
        catchup.ticks,
        world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == HOUSE_RETAIL_ACTOR)
            .count(),
        world
            .inventory
            .instances
            .values()
            .filter(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR)
            .count(),
    );
}

#[test]
fn virtual_offer_pool_attributes_are_unique_bounded_and_deterministic() {
    let fixture = synthetic_virtual_fixture(735);
    let world = &fixture.world;
    let sku = &fixture.unique_sku;
    let meta = world.catalog.sku(sku).expect("virtual sku meta");
    let (lo, hi) = engine::vault::resolve_float_bounds(
        meta.min_float_micro,
        meta.max_float_micro,
        meta.wear.as_deref(),
    );
    let offers = engine::vault::virtual_offer_pool(world, sku);
    assert!(!offers.is_empty(), "virtual pool for {sku}");
    let mut seen_keys = BTreeSet::new();
    for offer in &offers {
        assert!(
            offer.float_micro >= lo && offer.float_micro <= hi,
            "{} float {} outside {lo}..={hi}",
            offer.id,
            offer.float_micro
        );
        let pattern_seed = offer.pattern_seed.expect("virtual pattern seed");
        assert!(
            seen_keys.insert((offer.float_micro, pattern_seed)),
            "duplicate virtual offer attribute key for {}: float {} seed {}",
            offer.id,
            offer.float_micro,
            pattern_seed
        );
    }
    assert_eq!(
        offers,
        engine::vault::virtual_offer_pool(world, sku),
        "virtual pool is deterministic"
    );
    let available = world.vault_available_offer_instances(sku);
    assert_eq!(
        available,
        world.vault_available_offer_instances(sku),
        "available virtual offers are stable"
    );
    assert!(
        available
            .iter()
            .all(|offer| { offer.float_micro >= lo && offer.float_micro <= hi }),
        "available virtual offers stay bounded"
    );

    // Floatless uniques bypass the dedupe loop and build identical offers.
    let vanilla_offers = engine::vault::virtual_offer_pool(world, &fixture.vanilla_sku);
    assert!(!vanilla_offers.is_empty());
    assert!(vanilla_offers.iter().all(|offer| {
        offer.float_micro == 0
            && offer.pattern_seed == Some(0)
            && offer.pattern_tier.is_none()
            && offer.pattern_label.is_none()
    }));
    assert_eq!(
        vanilla_offers,
        engine::vault::virtual_offer_pool(world, &fixture.vanilla_sku),
        "floatless virtual pool is deterministic"
    );
    let vanilla_slots: BTreeSet<u32> = vanilla_offers
        .iter()
        .map(|offer| parse_virtual_instance_id(&offer.id).expect("slot").1)
        .collect();
    assert_eq!(vanilla_slots.len(), vanilla_offers.len());
}

#[test]
fn virtual_floatless_bulk_checkout_mints_distinct_concrete_instances() {
    let mut fixture = synthetic_virtual_fixture(737);
    fixture
        .world
        .rules
        .vault
        .intake
        .initial
        .unique_skin_stock_range = vec![4, 4];
    let profile = funded_profile(&mut fixture.world, "Virtual Floatless Buyer");
    let world = &mut fixture.world;
    let sku = fixture.vanilla_sku.clone();
    let offers = engine::vault::virtual_offer_pool(world, &sku);
    assert_eq!(offers.len(), 4);
    assert!(offers.iter().all(|offer| {
        offer.float_micro == 0
            && offer.pattern_seed == Some(0)
            && offer.pattern_tier.is_none()
            && offer.pattern_label.is_none()
    }));
    let quote = sku_quote(world, &sku, Some(&profile)).expect("sku quote");
    for offer in &offers {
        let instance_q = instance_quote(world, offer, Some(&profile)).expect("instance quote");
        assert_eq!(instance_q.sale_cents, quote.sale_cents);
        assert_eq!(instance_q.premiums.float_bps, 0);
        assert_eq!(instance_q.premiums.pattern_bps, 0);
        assert_eq!(instance_q.premiums.total_bps, 0);
    }
    let stock_before = world.vault_stock_units(&sku);
    assert_eq!(stock_before, 4);
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(2),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: None,
        accept_changed: false,
    };
    let too_many = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(5),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: false,
    };
    let oos = world
        .preview_checkout(&profile, &too_many)
        .expect("preview");
    assert!(!oos.all_available);
    assert_eq!(oos.lines[0].reason.as_deref(), Some("out_of_stock"));
    assert_eq!(oos.lines[0].available, 4);
    let preview = world.preview_checkout(&profile, &request).expect("preview");
    assert!(preview.all_available);
    assert_eq!(preview.lines[0].kind, "bulk");
    assert_eq!(preview.lines[0].unit_price_cents, quote.sale_cents);
    assert_eq!(preview.lines[0].available, 4);
    assert_eq!(preview.item_count, 2);
    let result = world
        .execute_checkout(&profile, &request, world.world_time_ms)
        .expect("bulk checkout");
    assert_eq!(result.purchased_instances.len(), 2);
    assert!(result.purchased_stacks.is_empty());
    let unique_ids: BTreeSet<&String> = result.purchased_instances.iter().collect();
    assert_eq!(unique_ids.len(), 2);
    for id in &result.purchased_instances {
        assert!(id.starts_with("vinst_"));
        let instance = world.instance(id).expect("minted instance");
        assert_eq!(instance.owner_id, profile);
        assert_eq!(instance.sku, sku);
        assert_eq!(instance.float_micro, 0);
        assert_eq!(instance.pattern_seed, Some(0));
        assert!(instance.pattern_tier.is_none());
        assert!(instance.pattern_label.is_none());
        assert_eq!(instance.cost_basis_cents, quote.sale_cents);
        assert_eq!(instance.lock_kind, Some(LockKind::Purchase));
        assert!(!instance.promo_purchase);
    }
    assert_eq!(world.vault_stock_units(&sku), stock_before - 2);
    let sold = world.vault_virtual_sold_slots(&sku);
    assert_eq!(sold, BTreeSet::from([0, 1]));
    let remaining = world.vault_available_offer_instances(&sku);
    assert_eq!(remaining.len(), 2);
    assert!(remaining.iter().all(|offer| {
        parse_virtual_instance_id(&offer.id).is_some_and(|(_, slot)| !sold.contains(&slot))
    }));
}

#[test]
#[allow(clippy::too_many_lines)]
fn virtual_lazy_materialization_supports_u32_offers_above_255_and_ledger_conservation() {
    let mut fixture = synthetic_virtual_fixture_with_config(760, |content| {
        content.config.vault.intake.initial.unique_skin_stock_range = vec![300, 300];
        for cap in content.config.vault.intake.category_caps.values_mut() {
            cap.max_units = u64::MAX / 4;
            cap.max_fvm_cents = i64::MAX / 4;
            cap.max_share_house_bps = 20_000;
        }
    });
    let profile = funded_profile(&mut fixture.world, "Virtual Ledger");
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let world = &mut fixture.world;
    // Keep the sub-$1 unique outside the price-cap bands so its fallback
    // baseline can stay at 300 units and exercise u32 slots above 255.
    world
        .market
        .seeds
        .get_mut(&unique_sku)
        .expect("unique seed")
        .seed_price_cents = 50;
    let snapshot_bytes_before = serde_json::to_vec(&world.to_snapshot_value().expect("snapshot"))
        .expect("encode snapshot")
        .len();

    // Stackable lazy materialization records house allocation in the ledger.
    let stack_before = world.supply_float_view(&stack_sku);
    let stack_stock = world.vault_stock_units(&stack_sku);
    let baseline = world
        .ensure_vault_house_supply(&stack_sku)
        .expect("materialize stack baseline");
    assert_eq!(baseline, stack_stock);
    world
        .validate_supply_ledger()
        .expect("stack materialization valid");
    let stack_after = world.supply_float_view(&stack_sku);
    assert_eq!(
        stack_after.minted_units,
        stack_before.minted_units + baseline
    );
    assert_eq!(stack_after.house_units, stack_before.house_units + baseline);
    assert_eq!(stack_after.live_units, stack_before.live_units + baseline);

    // Phantom oversell is rejected before any mutation/materialization.
    let quote = sku_quote(world, &stack_sku, Some(&profile)).expect("stack quote");
    let oversell = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(stack_stock + 1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: None,
        accept_changed: true,
    };
    let before_failed = world.clone();
    let err = world
        .execute_checkout(&profile, &oversell, world.world_time_ms)
        .expect_err("phantom oversell rejected");
    assert!(
        matches!(err, engine::WorldError::VaultOutOfStock { .. }),
        "{err:?}"
    );
    assert_eq!(*world, before_failed);

    // Unique baseline materializes 300 concrete house offers including slots
    // above 255; checkout transfers the exact offer instance to the player.
    let unique_before = world.supply_float_view(&unique_sku);
    let unique_baseline = world
        .ensure_vault_house_supply(&unique_sku)
        .expect("materialize unique baseline");
    assert_eq!(unique_baseline, 300);
    world
        .validate_supply_ledger()
        .expect("unique materialization valid");
    let unique_after = world.supply_float_view(&unique_sku);
    assert_eq!(unique_after.minted_units, unique_before.minted_units + 300);
    assert_eq!(unique_after.unique_units, unique_before.unique_units + 300);
    assert_eq!(unique_after.house_units, unique_before.house_units + 300);
    let offers = world.vault_available_offer_instances(&unique_sku);
    assert_eq!(offers.len(), 300);
    let high_offer = offers
        .iter()
        .find(|offer| parse_virtual_instance_id(&offer.id).is_some_and(|(_, slot)| slot == 299))
        .expect("slot 299 offer materialized")
        .clone();
    let high_quote = instance_quote(world, &high_offer, Some(&profile)).expect("high quote");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(high_offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(high_quote.sale_cents),
        }],
        expected_total_cents: Some(high_quote.sale_cents),
        accept_changed: false,
    };
    let result = world
        .execute_checkout(&profile, &request, world.world_time_ms)
        .expect("slot 299 checkout");
    assert_eq!(result.purchased_instances, vec![high_offer.id.clone()]);
    assert_eq!(
        world
            .instance(&high_offer.id)
            .expect("transferred instance")
            .owner_id,
        profile
    );
    assert!(world.vault_virtual_sold_slots(&unique_sku).contains(&299));
    assert_eq!(world.vault_stock_units(&unique_sku), 299);
    world
        .validate_supply_ledger()
        .expect("ledger valid after slot 299 transfer");
    let unique_final = world.supply_float_view(&unique_sku);
    assert_eq!(
        unique_final.minted_units, unique_after.minted_units,
        "sale is a transfer, not a mint"
    );
    assert_eq!(unique_final.house_units, unique_after.house_units - 1);
    assert_eq!(unique_final.player_units, unique_after.player_units + 1);
    let snapshot_bytes_after = serde_json::to_vec(&world.to_snapshot_value().expect("snapshot"))
        .expect("encode snapshot")
        .len();
    assert!(
        snapshot_bytes_after >= snapshot_bytes_before
            && snapshot_bytes_after - snapshot_bytes_before < 4 * 1024 * 1024,
        "lazy materialization adds bounded state: before={snapshot_bytes_before} after={snapshot_bytes_after}"
    );
    assert!(
        snapshot_bytes_after < 8 * 1024 * 1024,
        "materialized virtual snapshot stays bounded: {snapshot_bytes_after} bytes"
    );
}

fn house_units_for_sku(world: &World, sku: &str) -> u64 {
    let instances = u64::try_from(
        world
            .inventory
            .instances
            .values()
            .filter(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR && instance.sku == sku)
            .count(),
    )
    .unwrap_or(u64::MAX);
    let stacks: u64 = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == HOUSE_RETAIL_ACTOR && stack.sku == sku)
        .map(|stack| stack.qty)
        .fold(0u64, u64::saturating_add);
    instances.saturating_add(stacks)
}

#[test]
#[allow(clippy::too_many_lines)]
fn lazy_house_baseline_growth_and_rotation_track_house_stock_and_ledger() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(762);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let stack_category = fixture
        .catalog
        .sku(&stack_sku)
        .expect("stack meta")
        .category
        .clone();
    let unique_category = fixture
        .catalog
        .sku(&unique_sku)
        .expect("unique meta")
        .category
        .clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let unique_name = sku_market_hash_name(&fixture.catalog, &unique_sku);
    let low_book = pb_book(vec![
        pb_live(&stack_name, 3, 50),
        pb_live(&unique_name, 3, 50),
    ]);
    let high_book = pb_book(vec![
        pb_live(&stack_name, 501, 50),
        pb_live(&unique_name, 501, 50),
    ]);
    let profile = funded_profile(&mut fixture.world, "Growth Trader");
    let world = &mut fixture.world;

    world
        .apply_pricebook(&low_book, &"1".repeat(64))
        .expect("apply scarce tier");
    assert_eq!(
        world.applied_supply_tier(&stack_sku),
        Some(SupplyTier::Scarce)
    );
    assert_eq!(
        world.applied_supply_tier(&unique_sku),
        Some(SupplyTier::Scarce)
    );
    let low_stack_baseline = SupplyTier::Scarce.effective_base_units(true, &stack_category, 50, 0);
    let low_unique_baseline =
        SupplyTier::Scarce.effective_base_units(false, &unique_category, 50, 0);
    assert_eq!(
        world
            .ensure_vault_house_supply(&stack_sku)
            .expect("stack low"),
        low_stack_baseline
    );
    assert_eq!(
        world
            .ensure_vault_house_supply(&unique_sku)
            .expect("unique low"),
        low_unique_baseline
    );
    // Sell one stack unit and one unique offer at the low tier so the
    // subsequent growth must preserve sold counters and sold slot identity.
    let stack_quote = sku_quote(world, &stack_sku, Some(&profile)).expect("stack quote");
    let stack_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: Some(stack_quote.sale_cents),
        }],
        expected_total_cents: Some(stack_quote.sale_cents),
        accept_changed: false,
    };
    world
        .execute_checkout(&profile, &stack_request, world.world_time_ms)
        .expect("low checkout stack");
    let low_offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let (_, sold_slot) =
        parse_virtual_instance_id(&low_offer.id).expect("low unique offer id parses");
    let low_quote = instance_quote(world, &low_offer, Some(&profile)).expect("low unique quote");
    let unique_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(low_offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(low_quote.sale_cents),
        }],
        expected_total_cents: Some(low_quote.sale_cents),
        accept_changed: false,
    };
    world
        .execute_checkout(&profile, &unique_request, world.world_time_ms)
        .expect("low checkout unique");
    assert_eq!(world.vault_stock_units(&stack_sku), low_stack_baseline - 1);
    assert_eq!(
        world.vault_stock_units(&unique_sku),
        low_unique_baseline - 1
    );
    assert!(
        world
            .vault_virtual_sold_slots(&unique_sku)
            .contains(&sold_slot)
    );
    world
        .validate_supply_ledger()
        .expect("low tier ledger valid");

    let high_stack_baseline =
        SupplyTier::Abundant.effective_base_units(true, &stack_category, 50, 0);
    let high_unique_baseline =
        SupplyTier::Abundant.effective_base_units(false, &unique_category, 50, 0);
    for cycle in 0..2_u64 {
        world
            .apply_pricebook(&high_book, &format!("{:064x}", 20 + cycle * 2))
            .expect("grow to abundant tier");
        assert_eq!(world.vault_stock_units(&stack_sku), high_stack_baseline - 1);
        assert_eq!(
            house_units_for_sku(world, &stack_sku),
            world.vault_stock_units(&stack_sku),
            "growth materializes full house stock (cycle {cycle})"
        );
        assert_eq!(
            world.vault_stock_units(&unique_sku),
            high_unique_baseline - 1
        );
        assert_eq!(
            house_units_for_sku(world, &unique_sku),
            world.vault_stock_units(&unique_sku),
            "growth materializes full unique offers (cycle {cycle})"
        );
        let offers = world.vault_available_offer_instances(&unique_sku);
        assert_eq!(
            u64::try_from(offers.len()).unwrap_or(0),
            high_unique_baseline - 1,
            "offer count matches tracked stock (cycle {cycle})"
        );
        assert!(offers.iter().all(|offer| {
            parse_virtual_instance_id(&offer.id).is_some_and(|(_, slot)| slot != sold_slot)
        }));
        let ids: BTreeSet<&str> = offers.iter().map(|offer| offer.id.as_str()).collect();
        assert_eq!(ids.len(), offers.len());
        assert!(
            world
                .vault_virtual_sold_slots(&unique_sku)
                .contains(&sold_slot)
        );
        world
            .validate_supply_ledger()
            .expect("high tier ledger valid after growth");

        world
            .apply_pricebook(&low_book, &format!("{:064x}", 21 + cycle * 2))
            .expect("shrink back to scarce tier");
        assert_eq!(world.vault_stock_units(&stack_sku), low_stack_baseline - 1);
        assert_eq!(
            house_units_for_sku(world, &stack_sku),
            world.vault_stock_units(&stack_sku),
            "shrink retracts lazy house stock (cycle {cycle})"
        );
        assert_eq!(
            world.vault_stock_units(&unique_sku),
            low_unique_baseline - 1
        );
        assert_eq!(
            house_units_for_sku(world, &unique_sku),
            world.vault_stock_units(&unique_sku),
            "shrink retracts lazy unique offers (cycle {cycle})"
        );
        assert_eq!(
            u64::try_from(world.vault_available_offer_instances(&unique_sku).len()).unwrap_or(0),
            low_unique_baseline - 1
        );
        assert!(
            world
                .vault_virtual_sold_slots(&unique_sku)
                .contains(&sold_slot)
        );
        world
            .validate_supply_ledger()
            .expect("low tier ledger valid after shrink");
    }

    // Final growth must support a large checkout successfully (no stale
    // baseline cap and no phantom stock).
    world
        .apply_pricebook(&high_book, &"9".repeat(64))
        .expect("final growth");
    let large_qty = 100;
    let quote = sku_quote(world, &stack_sku, Some(&profile)).expect("large quote");
    let large_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(large_qty),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(
            quote
                .sale_cents
                .saturating_mul(i64::try_from(large_qty).unwrap_or(i64::MAX)),
        ),
        accept_changed: false,
    };
    let preview = world
        .preview_checkout(&profile, &large_request)
        .expect("large preview");
    assert!(preview.all_available);
    world
        .execute_checkout(&profile, &large_request, world.world_time_ms)
        .expect("large checkout succeeds after tier growth");
    assert_eq!(
        world.vault_stock_units(&stack_sku),
        high_stack_baseline - 1 - large_qty
    );
    assert_eq!(
        house_units_for_sku(world, &stack_sku),
        world.vault_stock_units(&stack_sku)
    );
    world
        .validate_supply_ledger()
        .expect("ledger valid after large sale");
}

#[test]
fn pricebook_reconcile_propagates_house_supply_errors_and_rolls_back() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(763);
    let stack_sku = fixture.stack_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let high_book = pb_book(vec![pb_live(&stack_name, 501, 1_000)]);
    let low_book = pb_book(vec![pb_unavailable(&stack_name)]);
    let world = &mut fixture.world;
    world
        .apply_pricebook(&high_book, &"a".repeat(64))
        .expect("apply high");
    let high_baseline = SupplyTier::Abundant.effective_base_units(true, "stickers", 1_000, 0);
    assert_eq!(high_baseline, 8);
    assert_eq!(
        world
            .ensure_vault_house_supply(&stack_sku)
            .expect("materialize high"),
        high_baseline
    );
    assert_eq!(world.vault_stock_units(&stack_sku), high_baseline);
    // Corrupt the ledger house bucket so shrinking cannot retract baseline
    // supply; the reconcile error must propagate and roll back the whole
    // artifact application.
    let supply = world
        .supply_ledger
        .skus
        .get_mut(&stack_sku)
        .expect("ledger supply");
    supply.house_units = 0;
    let before = world.clone();
    let err = world
        .apply_pricebook(&low_book, &"b".repeat(64))
        .expect_err("reconcile failure must propagate");
    assert!(matches!(err, engine::WorldError::InvalidQty(_)), "{err:?}");
    assert_eq!(
        *world, before,
        "failed apply_pricebook rolls back all state"
    );
    assert_eq!(
        world.applied_supply_tier(&stack_sku),
        Some(SupplyTier::Abundant)
    );
    assert_eq!(world.vault_stock_units(&stack_sku), high_baseline);
}

#[test]
fn purchasable_stack_units_do_not_double_count_materialized_lazy_baseline() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(764);
    let stack_sku = fixture.stack_sku.clone();
    let profile = funded_profile(&mut fixture.world, "Purchasable Trader");
    let world = &mut fixture.world;
    let baseline = world.vault_stock_units(&stack_sku);
    assert_eq!(
        world.vault_purchasable_stock_units(&stack_sku),
        baseline,
        "unmaterialized virtual stack exposes its full deterministic stock"
    );
    let now = world.world_time_ms;
    world
        .create_vault_promo(
            &stack_sku,
            "scheduled",
            2_000,
            baseline + 10,
            now,
            now + 3_600_000,
        )
        .expect("promo");
    assert_eq!(
        world.vault_effective_promo_available_units(&stack_sku),
        Some(baseline)
    );
    assert_eq!(
        world
            .ensure_vault_house_supply(&stack_sku)
            .expect("materialize"),
        baseline
    );
    assert_eq!(world.vault_purchasable_stock_units(&stack_sku), baseline);
    assert_eq!(
        world.vault_effective_promo_available_units(&stack_sku),
        Some(baseline)
    );

    // Sell 2 concrete units into the house, then make the concrete stack
    // non-purchasable (collateral). Only the unlocked lazy baseline remains
    // purchasable; the concrete stack must not be double-counted as virtual.
    world
        .mint_stack(&profile, &stack_sku, 2, 200, "test_owned", None, None)
        .expect("player stack");
    let buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(2),
            stack_id: None,
        }],
    };
    world
        .execute_buyback(&profile, &buyback, now + 1)
        .expect("stack buyback");
    assert_eq!(world.vault_stock_units(&stack_sku), baseline + 2);
    assert_eq!(
        world.vault_purchasable_stock_units(&stack_sku),
        baseline + 2
    );
    let concrete_stack_id = world
        .inventory
        .stacks
        .values()
        .find(|stack| {
            stack.owner_id == HOUSE_RETAIL_ACTOR
                && stack.sku == stack_sku
                && stack.source == "vault_buyback"
                && stack.qty == 2
        })
        .map(|stack| stack.id.clone())
        .expect("concrete buyback stack");
    if let Some(stack) = world.inventory.stacks.get_mut(&concrete_stack_id) {
        stack.collateral_id = Some("credit".to_string());
    }
    assert_eq!(
        world.vault_purchasable_stock_units(&stack_sku),
        baseline,
        "collateralized concrete stock is not purchasable and lazy baseline is not double-counted"
    );
    assert_eq!(
        world.vault_effective_promo_available_units(&stack_sku),
        Some(baseline.min(baseline + 10))
    );
    world.validate_supply_ledger().expect("ledger valid");
}

#[test]
fn shop_trade_ledger_failure_rolls_back_materialization_and_trade() {
    use engine::exchange::{ShopGiveStackLine, ShopReceiveLine, ShopTradeRequest};

    let mut fixture = synthetic_virtual_fixture_relaxed_caps(765);
    let stack_sku = fixture.stack_sku.clone();
    let profile = funded_profile(&mut fixture.world, "Shop Rollback");
    let world = &mut fixture.world;
    world
        .mint_stack(&profile, &stack_sku, 2, 200, "test_owned", None, None)
        .expect("player give stack");
    let request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: stack_sku.clone(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = world
        .preview_shop_trade(&profile, &request)
        .expect("shop preview");
    assert!(
        preview.valid && preview.can_execute,
        "preview issues: {:?}",
        preview.issues
    );
    // Corrupt the player bucket so the give-stack ledger transfer fails after
    // lazy materialization planning/top-up starts.
    world
        .supply_ledger
        .skus
        .get_mut(&stack_sku)
        .expect("ledger supply")
        .player_units = 0;
    let before = world.clone();
    let err = world
        .execute_shop_trade(&profile, &request, world.world_time_ms)
        .expect_err("shop trade ledger failure");
    assert!(matches!(err, engine::WorldError::InvalidQty(_)), "{err:?}");
    assert_eq!(
        *world, before,
        "failed shop trade rolls back materialization, top-up and give stacks"
    );
    assert_eq!(
        house_units_for_sku(world, &stack_sku),
        0,
        "no baseline house mint survives failed shop trade"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn pricebook_price_only_rotation_uses_old_effective_reference_for_legacy_sold_units() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(781);
    let stack_sku = fixture.stack_sku.clone();
    let stack_name = sku_market_hash_name(&fixture.catalog, &stack_sku);
    let low_price_book = pb_book(vec![pb_live(&stack_name, 501, 50)]);
    let high_price_book = pb_book(vec![pb_live(&stack_name, 501, 1_000)]);
    fixture
        .world
        .apply_pricebook(&low_price_book, &"1".repeat(64))
        .expect("apply low-price abundant tier");
    let world = &mut fixture.world;
    assert_eq!(
        world.applied_supply_tier(&stack_sku),
        Some(SupplyTier::Abundant)
    );
    assert_eq!(world.vault_stock_units(&stack_sku), 400);
    let profile = funded_profile(world, "Price Only Trader");
    let _ = checkout_stack(world, &profile, &stack_sku, 3);
    assert_eq!(world.vault_stock_units(&stack_sku), 397);
    assert_eq!(world.vault.skus[&stack_sku].virtual_sold_units, Some(3));
    // Simulate a legacy snapshot with a stock override but no persisted counter.
    world
        .vault
        .skus
        .get_mut(&stack_sku)
        .expect("materialized state")
        .virtual_sold_units = None;

    world
        .apply_pricebook(&high_price_book, &"2".repeat(64))
        .expect("apply high-price same tier");
    assert_eq!(
        world.applied_supply_tier(&stack_sku),
        Some(SupplyTier::Abundant),
        "price-only rotation keeps the same supply tier"
    );
    assert_eq!(
        world.vault.skus[&stack_sku].virtual_sold_units,
        Some(3),
        "sold units derive from the old effective reference/baseline, not the new price cap"
    );
    assert_eq!(
        world.vault_stock_units(&stack_sku),
        5,
        "new price-capped baseline 8 minus sold 3"
    );
    assert_eq!(world.vault_target_units_micro(&stack_sku), 9_000_000);
}

#[test]
fn nonpositive_and_missing_effective_references_use_clamped_uncapped_semantics() {
    let mut fixture = synthetic_virtual_fixture(783);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let world = &mut fixture.world;
    world
        .market
        .supply_tiers
        .insert(stack_sku.clone(), SupplyTier::Abundant);
    world
        .market
        .supply_tiers
        .insert(unique_sku.clone(), SupplyTier::Abundant);

    for price in [0_i64, -500] {
        world
            .market
            .seeds
            .get_mut(&stack_sku)
            .expect("stack seed")
            .seed_price_cents = price;
        world
            .market
            .seeds
            .get_mut(&unique_sku)
            .expect("unique seed")
            .seed_price_cents = price;
        assert_eq!(
            world.vault_stock_units(&stack_sku),
            400,
            "non-positive price clamps to $0.01 (< $1 uncapped band)"
        );
        assert_eq!(world.vault_target_units_micro(&stack_sku), 401_000_000);
        assert_eq!(world.vault_stock_units(&unique_sku), 10);
        assert_eq!(world.vault_target_units_micro(&unique_sku), 11_000_000);
    }

    world.market.seeds.remove(stack_sku.as_str());
    world.market.seeds.remove(unique_sku.as_str());
    let stack_meta = world.catalog.sku(&stack_sku).expect("stack meta").clone();
    let stack_expected = SupplyTier::Abundant.effective_base_units(
        true,
        &stack_meta.category,
        stack_meta.seed_price_cents.max(1),
        world.catalog.sku_rarity_tier(&stack_meta),
    );
    assert_eq!(stack_expected, 400);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_expected);
    let unique_meta = world.catalog.sku(&unique_sku).expect("unique meta").clone();
    let unique_expected = SupplyTier::Abundant.effective_base_units(
        false,
        &unique_meta.category,
        unique_meta.seed_price_cents.max(1),
        world.catalog.sku_rarity_tier(&unique_meta),
    );
    assert_eq!(unique_expected, 10);
    assert_eq!(world.vault_stock_units(&unique_sku), unique_expected);
}

#[test]
fn finite_or_scarce_predicate_covers_tier0_scarce_and_price_capped_supply() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(780);
    let stack_sku = fixture.stack_sku.clone();
    let unique_sku = fixture.unique_sku.clone();
    let world = &mut fixture.world;

    world
        .market
        .supply_tiers
        .insert(stack_sku.clone(), SupplyTier::Finite);
    assert!(world.vault_finite_supply(&stack_sku));
    assert!(world.vault_finite_or_scarce_supply(&stack_sku));
    assert_eq!(world.vault_stock_units(&stack_sku), 0);
    assert_eq!(world.vault_target_units_micro(&stack_sku), 1_000_000);
    assert_eq!(world.vault_soft_cap_units(&stack_sku), 1);
    assert_eq!(world.vault_hard_cap_units(&stack_sku), 2);

    world
        .market
        .supply_tiers
        .insert(stack_sku.clone(), SupplyTier::Scarce);
    assert!(!world.vault_finite_supply(&stack_sku));
    assert!(world.vault_finite_or_scarce_supply(&stack_sku));
    assert_eq!(world.vault_stock_units(&stack_sku), 8);

    world
        .market
        .supply_tiers
        .insert(stack_sku.clone(), SupplyTier::Abundant);
    assert!(!world.vault_finite_or_scarce_supply(&stack_sku));
    assert_eq!(world.vault_stock_units(&stack_sku), 400);

    // A price-capped abundant unique ($1,000+ -> 1 unit) is scarce even though
    // its listing-depth tier is Abundant.
    world
        .market
        .seeds
        .get_mut(&unique_sku)
        .expect("unique seed")
        .seed_price_cents = 100_000;
    world
        .market
        .supply_tiers
        .insert(unique_sku.clone(), SupplyTier::Abundant);
    assert_eq!(world.vault_stock_units(&unique_sku), 1);
    assert!(!world.vault_finite_supply(&unique_sku));
    assert!(world.vault_finite_or_scarce_supply(&unique_sku));
}

#[test]
fn full_catalog_pricebook_supply_scale_caps_and_category_examples() {
    let data_dir = repository_data_dir();
    let catalog_text =
        std::fs::read_to_string(data_dir.join("catalog.json")).expect("read full catalog");
    let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
    let (_, content) = common::load_catalog_and_content(&data_dir);
    let mut world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("full catalog world initializes");
    let pricebook_text =
        std::fs::read_to_string(data_dir.join("pricebook.json")).expect("read pricebook");
    let book = domain::pricebook::parse_pricebook(&pricebook_text).expect("pricebook parses");
    world
        .apply_pricebook(
            &book,
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .expect("apply pricebook");

    let mut total_units = 0_u64;
    let mut total_fvm_cents = 0_i64;
    let mut sticker_units = 0_u64;
    let mut sticker_fvm_cents = 0_i64;
    let mut high_price_high_stock = 0_usize;
    let mut verified_categories = BTreeSet::new();
    for sku in &catalog.skus {
        if !world.is_sku_retail_sellable(&sku.id) {
            continue;
        }
        let meta = world.catalog.sku(&sku.id).expect("catalog meta");
        let price_cents = world
            .market
            .seeds
            .get(&sku.id)
            .map_or(sku.seed_price_cents.max(1), |seed| {
                seed.seed_price_cents.max(1)
            });
        let rarity_tier = world.catalog.sku_rarity_tier(meta);
        let tier = world.vault_supply_tier(&sku.id);
        let expected = match tier {
            Some(tier) => {
                tier.effective_base_units(meta.stackable, &meta.category, price_cents, rarity_tier)
            }
            None => world
                .vault_virtual_base_stock_for(&sku.id)
                .expect("fallback baseline"),
        };
        let stock = world.vault_stock_units(&sku.id);
        assert_eq!(
            stock, expected,
            "stock for {} ({} tier {tier:?}) must match shared effective model",
            sku.id, meta.category
        );
        let expected_target = if expected == 0 { 1 } else { expected + 1 };
        assert_eq!(
            world.vault_target_units_micro(&sku.id),
            i64::try_from(expected_target)
                .expect("target fits")
                .saturating_mul(1_000_000),
            "target for {} is max(1, effective + 1)",
            sku.id
        );
        if stock > 0 {
            verified_categories.insert(meta.category.clone());
        }
        let fvm = i64::try_from(stock)
            .unwrap_or(i64::MAX)
            .saturating_mul(price_cents);
        total_units = total_units.saturating_add(stock);
        total_fvm_cents = total_fvm_cents.saturating_add(fvm);
        if meta.category == "stickers" {
            sticker_units = sticker_units.saturating_add(stock);
            sticker_fvm_cents = sticker_fvm_cents.saturating_add(fvm);
        }
        if price_cents >= 100_000 && stock >= 100 {
            high_price_high_stock += 1;
        }
    }
    assert!(
        (450_000..=475_000).contains(&total_units),
        "total price-aware stock scale: {total_units}"
    );
    assert!(
        (450_000_000..=520_000_000).contains(&total_fvm_cents),
        "total price-aware stock FVM cents: {total_fvm_cents}"
    );
    assert!(
        (300_000..=340_000).contains(&sticker_units),
        "sticker stock scale: {sticker_units}"
    );
    assert!(
        (100_000_000..=120_000_000).contains(&sticker_fvm_cents),
        "sticker stock FVM cents: {sticker_fvm_cents}"
    );
    assert_eq!(
        high_price_high_stock, 0,
        "no >=$1,000 SKU may hold >=100 units"
    );
    for category in [
        "agents",
        "charms",
        "keys",
        "music_kits",
        "patches",
        "pins",
        "graffiti",
        "knives",
        "gloves",
        "equipment",
    ] {
        assert!(
            verified_categories.contains(category),
            "expected retail category {category} to have priced stock"
        );
    }

    // Research/owner examples end to end.
    let vox = "sticker-80_stack";
    assert_eq!(world.vault_stock_units(vox), 1);
    assert_eq!(world.vault_target_units_micro(vox), 2_000_000);
    assert_eq!(world.vault_soft_cap_units(vox), 2);
    assert_eq!(world.vault_hard_cap_units(vox), 4);
    let capsule = "crate-4273_stack";
    assert_eq!(world.vault_stock_units(capsule), 1);
    assert_eq!(world.vault_target_units_micro(capsule), 2_000_000);
    let dragon_lore = "skin-4f8d99d09ded_fn_normal";
    assert_eq!(world.vault_stock_units(dragon_lore), 1);
    assert_eq!(world.vault_target_units_micro(dragon_lore), 2_000_000);

    let by_display = |name: &str| {
        catalog
            .skus
            .iter()
            .find(|sku| sku.display_name == name)
            .unwrap_or_else(|| panic!("catalog SKU {name}"))
            .id
            .as_str()
    };
    let agent = by_display("'Blueberries' Buckshot | NSWC SEAL");
    assert_eq!(world.vault_stock_units(agent), 8);
    assert_eq!(world.vault_target_units_micro(agent), 9_000_000);
    let kilowatt = by_display("Kilowatt Case");
    assert_eq!(world.vault_stock_units(kilowatt), 80);
    assert_eq!(world.vault_target_units_micro(kilowatt), 81_000_000);
    let cheap_sticker = by_display("Sticker | ANNIHILATION | Paris 2023");
    assert_eq!(world.vault_stock_units(cheap_sticker), 400);
    assert_eq!(world.vault_target_units_micro(cheap_sticker), 401_000_000);

    // All ten limited/unmapped containers stay in catalog/tradability/Vault
    // listing with deterministic single-unit finite supply and no promos.
    let limited_skus = [
        "crate-4600_stack",
        "crate-4614_stack",
        "crate-4719_stack",
        "crate-4729_stack",
        "crate-4779_stack",
        "crate-4783_stack",
        "crate-4795_stack",
        "crate-4871_stack",
        "crate-4872_stack",
        "crate-5124_highlight_stack",
    ];
    for sku_id in limited_skus {
        assert!(
            catalog.skus.iter().any(|sku| sku.id == sku_id),
            "limited container {sku_id} missing from catalog"
        );
        assert!(world.vault_limited_supply(sku_id));
        assert!(world.vault_finite_supply(sku_id));
        assert!(world.vault_finite_or_scarce_supply(sku_id));
        assert_eq!(world.applied_supply_tier(sku_id), None);
        assert_eq!(world.vault_stock_units(sku_id), 1);
        assert_eq!(world.vault_target_units_micro(sku_id), 2_000_000);
        assert_eq!(world.vault_soft_cap_units(sku_id), 2);
        assert_eq!(world.vault_hard_cap_units(sku_id), 4);
        assert!(world.is_sku_tradable(sku_id));
        assert!(world.is_sku_retail_sellable(sku_id));
        assert_eq!(world.vault_purchasable_stock_units(sku_id), 1);
        let quote = sku_quote(&world, sku_id, None).expect("limited quote");
        assert_eq!(quote.stock_units, 1);
        assert!(quote.sale_cents > 0);
        assert!(
            world
                .create_vault_promo(sku_id, "scheduled", 2_000, 1, T0, T0 + 3_600_000)
                .is_err()
        );
    }
    let limited_in_catalog = catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "cases_capsules" && world.vault_limited_supply(&sku.id))
        .count();
    assert_eq!(
        limited_in_catalog, 10,
        "only the ten unmapped/limited containers are classified limited"
    );
    assert!(
        world
            .vault_clearance_candidates()
            .iter()
            .all(|candidate| !limited_skus.contains(&candidate.sku.as_str()))
    );
}
