//! Shared fixtures and helpers for virtual stock integration tests.

use domain::catalog::Catalog;
use domain::enums::Difficulty;
use domain::pricebook::{
    APP_ID, Availability, CURRENCY, GAME, PRICE_UNIT, PRICEBOOK_VERSION, PriceBook,
    PriceBookCoverage, PriceBookEntry, PriceBookSource, SCHEMA_VERSION, SKINPORT_API_BASE,
    SKINPORT_HISTORY_URL, SKINPORT_ITEMS_URL, SourceEndpoint,
};
use engine::vault::{
    CheckoutLineRequest, CheckoutRequest, IntakeState, VIRTUAL_STOCK_SKU_THRESHOLD, sku_quote,
};
use engine::world::{World, initialize_new_world};

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;

pub(super) struct VirtualFixture {
    pub(super) catalog: Catalog,
    pub(super) content: domain::content::ContentBundle,
    pub(super) world: World,
    pub(super) stack_sku: String,
    pub(super) unique_sku: String,
    pub(super) vanilla_sku: String,
}

pub(super) fn repository_data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

pub(super) fn pb_entry_with_qty(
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

pub(super) fn pb_live(name: &str, quantity: i64, median: i64) -> PriceBookEntry {
    pb_entry_with_qty(
        name,
        None,
        quantity,
        Availability::LiveListing,
        Some(median),
    )
}

pub(super) fn pb_unavailable(name: &str) -> PriceBookEntry {
    pb_entry_with_qty(name, None, 0, Availability::Unavailable, None)
}

pub(super) fn pb_book(mut entries: Vec<PriceBookEntry>) -> PriceBook {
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

pub(super) fn sku_market_hash_name(catalog: &Catalog, sku: &str) -> String {
    catalog
        .skus
        .iter()
        .find(|entry| entry.id == sku)
        .and_then(|entry| entry.market_hash_name.clone())
        .unwrap_or_else(|| panic!("catalog SKU `{sku}` has a market_hash_name"))
}

pub(super) fn synthetic_virtual_fixture(seed: u64) -> VirtualFixture {
    synthetic_virtual_fixture_with_caps(seed, false)
}

pub(super) fn synthetic_virtual_fixture_relaxed_caps(seed: u64) -> VirtualFixture {
    synthetic_virtual_fixture_with_caps(seed, true)
}

pub(super) fn synthetic_virtual_fixture_with_caps(
    seed: u64,
    relax_category_caps: bool,
) -> VirtualFixture {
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

pub(super) fn synthetic_virtual_fixture_relaxed_caps_named_cases(seed: u64) -> VirtualFixture {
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

pub(super) fn synthetic_virtual_fixture_with_config(
    seed: u64,
    mutate_content: impl FnOnce(&mut domain::content::ContentBundle),
) -> VirtualFixture {
    synthetic_virtual_fixture_with_catalog(seed, mutate_content, |_| {})
}

pub(super) fn synthetic_virtual_fixture_with_limited_containers(seed: u64) -> VirtualFixture {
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

pub(super) fn synthetic_virtual_fixture_with_catalog(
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

pub(super) fn funded_profile(world: &mut World, name: &str) -> String {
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

pub(super) fn ready_stackable_sku(world: &World, catalog: &Catalog) -> String {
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

pub(super) fn checkout_stack(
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
