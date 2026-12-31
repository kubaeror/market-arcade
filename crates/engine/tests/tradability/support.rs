//! Shared constants, fixtures and helpers for tradability integration tests.

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::{ContactId, Difficulty, Wallet};
use engine::vault::{CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR, Promo};
use engine::world::{World, initialize_new_world};

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const DAY: i64 = 86_400_000;
pub(super) const KEY: &str = "key-1385_stack";
pub(super) const KEY_BASE: &str = "key-1385";
pub(super) const STICKER: &str = "sticker-34_stack";
pub(super) const UNIQUE: &str = "skin-24736fc09703_fn_normal";
pub(super) const HIDDEN_SKU: &str = "collectible-medal-test_stack";
pub(super) const NON_TRADABLE_UNIQUE_SKU: &str = "collectible-coin-test";
pub(super) const SOUVENIR_BASE: &str = "sticker-souvenir-test";
pub(super) const SOUVENIR_SKU: &str = "sticker-souvenir-test_stack";

pub(super) fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile(name, Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

pub(super) fn unlock(world: &mut World, profile: &str, contact: ContactId, level: u8) {
    let state = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&contact)
        .expect("contact");
    state.unlocked = true;
    state.level = level;
}

pub(super) fn fund_profile(world: &mut World, profile: &str, vault: i64, market: i64) {
    let now = world.world_time_ms;
    let (current_vault, current_market) = {
        let balances = &world.profile(profile).expect("profile").balances;
        (balances.vault_cents, balances.market_cents)
    };
    for (wallet, target, current) in [
        (Wallet::Vault, vault, current_vault),
        (Wallet::Market, market, current_market),
    ] {
        if target > current {
            engine::economy::fund_external_contribution(
                world,
                profile,
                wallet,
                target - current,
                engine::economy::ExternalFundingKind::EntrantCapital,
                Some(format!("test_fund:{profile}:{wallet:?}")),
                "test funding",
                now,
            )
            .expect("fund profile");
        }
    }
}

/// World containing a non-stackable, non-tradable collectible SKU for unique
/// instance rejection tests without violating the supply ledger invariant
/// (unique instances must target non-stackable SKUs).
pub(super) fn non_tradable_unique_world() -> (World, String) {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut catalog: Catalog = catalog;
    let mut base = catalog
        .base_item("collectible-874")
        .expect("collectible base")
        .clone();
    base.id = "collectible-coin-test".to_string();
    base.name = "Test Coin".to_string();
    base.kind = Some("coin".to_string());
    base.stackable = false;
    let mut sku = catalog
        .sku("collectible-874_stack")
        .expect("collectible sku")
        .clone();
    sku.id = NON_TRADABLE_UNIQUE_SKU.to_string();
    sku.base_id = "collectible-coin-test".to_string();
    sku.display_name = "Test Coin".to_string();
    sku.stackable = false;
    catalog.base_items.push(base);
    catalog.skus.push(sku);
    let mut world =
        initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world");
    let alice = world
        .create_profile("Alice", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, alice)
}

pub(super) fn hidden_collectible_world() -> World {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut catalog: Catalog = catalog;
    let mut base = catalog
        .base_item("collectible-874")
        .expect("collectible base")
        .clone();
    base.id = "collectible-medal-test".to_string();
    base.name = "Service Medal Test".to_string();
    base.kind = Some("service_medal".to_string());
    let mut sku = catalog
        .sku("collectible-874_stack")
        .expect("collectible sku")
        .clone();
    sku.id = HIDDEN_SKU.to_string();
    sku.base_id = "collectible-medal-test".to_string();
    sku.display_name = "Service Medal Test".to_string();
    catalog.base_items.push(base);
    catalog.skus.push(sku);
    let content: ContentBundle = content;
    initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world")
}

pub(super) fn souvenir_only_world() -> World {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut catalog: Catalog = catalog;
    let mut base = catalog
        .sku(STICKER)
        .and_then(|sku| catalog.base_item(&sku.base_id))
        .expect("sticker base")
        .clone();
    base.id = SOUVENIR_BASE.to_string();
    base.name = "Sticker | Souvenir Test".to_string();
    base.souvenir_only = true;
    let mut sku = catalog.sku(STICKER).expect("sticker sku").clone();
    sku.id = SOUVENIR_SKU.to_string();
    sku.base_id = SOUVENIR_BASE.to_string();
    sku.display_name = "Sticker | Souvenir Test".to_string();
    sku.tags.push("souvenir_only".to_string());
    catalog.base_items.push(base);
    catalog.skus.push(sku);
    let content: ContentBundle = content;
    initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world")
}

pub(super) fn ensure_house_stack(world: &mut World, sku: &str, qty: u64) {
    let meta = world.catalog.sku(sku).expect("sku meta").clone();
    let price = meta.seed_price_cents.max(1);
    world
        .mint_stack(
            HOUSE_RETAIL_ACTOR,
            sku,
            qty,
            price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
            "test_house",
            None,
            None,
        )
        .expect("mint house stack");
    world.vault_adjust_stock(sku, i64::try_from(qty).unwrap_or(i64::MAX));
    let _ = world.refresh_vault_intake_sku(sku, world.world_time_ms);
}

pub(super) fn buy_promo_stack(
    world: &mut World,
    profile: &str,
    sku: &str,
    qty: u64,
    days: i64,
) -> (Promo, i64, i64) {
    ensure_house_stack(world, sku, qty.max(1));
    let now = world.world_time_ms;
    let promo = world
        .create_vault_promo(
            sku,
            "scheduled",
            5_000,
            qty + 10,
            now,
            now + days.saturating_mul(DAY),
        )
        .expect("promo");
    let quote = engine::vault::pricing::sku_quote(world, sku, Some(profile)).expect("quote");
    let sale = quote.sale_cents;
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.to_string()),
            qty: Some(qty),
            expected_unit_price_cents: Some(sale),
        }],
        expected_total_cents: Some(sale.saturating_mul(i64::try_from(qty).unwrap_or(1))),
        accept_changed: true,
    };
    let result = world
        .execute_checkout(profile, &request, now)
        .expect("promo checkout");
    (promo, sale, result.total_cents)
}

pub(super) fn guard_cap(world: &World, cost_basis_cents: i64) -> i64 {
    world.promo_purchase_guard_cap(cost_basis_cents)
}

pub(super) fn mint_promo_instance(world: &mut World, owner: &str, sku: &str, basis: i64) -> String {
    let id = world
        .mint_instance(owner, sku, 100_000, None, None, basis, "test", None, None)
        .expect("instance");
    world
        .inventory
        .instances
        .get_mut(&id)
        .expect("instance")
        .promo_purchase = true;
    id
}

pub(super) fn legacy_promo(sku: &str, now: i64) -> Promo {
    Promo {
        id: "promo_legacy_0001".to_string(),
        kind: "scheduled".to_string(),
        sku: sku.to_string(),
        discount_bps: 5_000,
        qty_limit: 10,
        qty_sold: 0,
        start_at_ms: now,
        end_at_ms: now + DAY,
        created_at_ms: now,
        campaign_id: None,
        campaign_kind: None,
    }
}
