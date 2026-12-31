//! Shared constants, fixtures and helpers for progression flow integration tests.

use domain::enums::Difficulty;
use engine::progression::state::QuestStatus;
use engine::world::{World, initialize_new_world, initialize_new_world_with_pricebook};

use crate::common;

pub(super) const DAY: i64 = 86_400_000;
pub(super) const TICK: i64 = 300_000;
/// Aligned to a week/rotation boundary (1000 weeks = 250 rotations).
pub(super) const T0: i64 = 7 * DAY * 1000;

pub(super) fn new_world_at(now_ms: i64) -> World {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, 730, now_ms).expect("world")
}

pub(super) fn new_world() -> World {
    new_world_at(T0)
}

pub(super) fn full_pricebook_world_at(now_ms: i64) -> World {
    let data_dir = common::repository_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let pricebook_text =
        std::fs::read_to_string(data_dir.join("pricebook.json")).expect("read pricebook.json");
    let book = domain::pricebook::parse_pricebook(&pricebook_text).expect("pricebook parses");
    let sha = "b".repeat(64);
    initialize_new_world_with_pricebook(
        &catalog,
        &content,
        &content.config,
        730,
        now_ms,
        Some((&book, &sha)),
    )
    .expect("full pricebook world")
    .0
}

pub(super) fn profile(world: &mut World, name: &str) -> String {
    world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id
}

/// Advances one tick crossing a specific boundary timestamp.
pub(super) fn jump_to_boundary_and_tick(world: &mut World, boundary_ms: i64) {
    world.world_time_ms = boundary_ms - TICK;
    world.advance_ticks(1);
}

pub(super) fn real_market_trade(world: &mut World, buyer: &str, now: i64) -> String {
    let sku = "sticker-34_stack".to_string();
    let actor = format!("bot_tester_{}", world.market.next_trade_serial);
    world
        .mint_stack(&actor, &sku, 2, 100, "test", None, None)
        .expect("mint");
    let sell = engine::market::requests::OrderRequest {
        kind: "limit".into(),
        side: "sell".into(),
        sku: sku.clone(),
        price_cents: Some(200),
        qty: 1,
        ..Default::default()
    };
    world.place_order(&actor, &sell, now).expect("sell rests");
    let buy = engine::market::requests::OrderRequest {
        kind: "market".into(),
        side: "buy".into(),
        sku: sku.clone(),
        qty: 1,
        max_price_per_unit_cents: Some(200),
        ..Default::default()
    };
    let fill = world.place_order(buyer, &buy, now).expect("buy fill");
    assert_eq!(fill.trades.len(), 1);
    sku
}

pub(super) fn activate_quest_record(world: &mut World, profile_id: &str, quest_id: &str) {
    let quest = world
        .progression
        .content
        .quests
        .get(quest_id)
        .cloned()
        .expect("quest");
    let now_world = world.world_time_ms;
    let state = world.ensure_progression_mut(profile_id).expect("state");
    let mut record = engine::progression::state::QuestRecord::new(QuestStatus::Active, None);
    record.accepted_at_ms = Some(now_world);
    record.objectives =
        vec![engine::progression::state::ObjectiveProgress::default(); quest.objectives.len()];
    record.optional_objectives = vec![
        engine::progression::state::ObjectiveProgress::default();
        quest.optional_objectives.len()
    ];
    state.quests.insert(quest_id.to_string(), record);
}

pub(super) fn boost_until_profit(
    world: &mut World,
    profile_id: &str,
    request: &engine::vault::BuybackRequest,
    cost_basis_cents: i64,
    target_profit_cents: i64,
    max_steps: usize,
) {
    for _ in 0..max_steps {
        if let Ok(preview) = world.preview_buyback(profile_id, request)
            && preview.total_cents.saturating_sub(cost_basis_cents) >= target_profit_cents
        {
            return;
        }
        let sku = request
            .items
            .first()
            .and_then(|item| {
                item.sku.clone().or_else(|| {
                    item.instance_id
                        .as_deref()
                        .and_then(|id| world.inventory.instances.get(id))
                        .map(|instance| instance.sku.clone())
                })
            })
            .expect("line sku");
        let _ = world.apply_reference_shock(&sku, 3_000);
        world.advance_ticks(1);
    }
}

pub(super) fn high_value_sku(world: &World, index: usize) -> String {
    let mut skus: Vec<(String, i64)> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 40_000)
        .map(|(id, meta)| (id.clone(), meta.seed_price_cents))
        .collect();
    skus.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    skus[index % skus.len()].0.clone()
}

pub(super) fn mint_unique_item(world: &mut World, owner: &str, sku: &str, basis: i64) -> String {
    let meta = world.catalog.sku(sku).expect("sku meta").clone();
    world
        .mint_instance(
            owner,
            sku,
            100_000,
            meta.wear.clone(),
            meta.edition.clone(),
            basis,
            "test",
            None,
            None,
        )
        .expect("mint unique")
}

pub(super) fn buy_liquidation_lot(
    world: &mut World,
    firm: &str,
    alice: &str,
    sku: &str,
    now: i64,
) -> String {
    let instance_id = mint_unique_item(world, firm, sku, 100);
    let lot = world
        .create_liquidation_lot(
            firm,
            &engine::lots::CreateLiquidationRequest {
                title: "Failed firm liquidation".to_string(),
                description: "Forced sale".to_string(),
                instances: vec![instance_id.clone()],
                start_price_cents: 50,
                buy_now_cents: Some(100),
                duration_ms: 21_600_000,
                source: "liquidation:firm".to_string(),
                ..Default::default()
            },
            now,
        )
        .expect("liquidation lot");
    world
        .buy_lot_now(alice, &lot.id, now)
        .expect("buy liquidation lot");
    instance_id
}

pub(super) fn apply_stickers_to_new_skin(world: &mut World, alice: &str, qty: u64, now: i64) {
    let skin_id = world
        .mint_instance(
            alice,
            "skin-24736fc09703_fn_normal",
            100_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            300,
            "test",
            None,
            None,
        )
        .expect("skin");
    world
        .mint_stack(alice, "sticker-34_stack", qty, 50, "test", None, None)
        .expect("stickers");
    world
        .apply_sticker_craft(
            alice,
            &skin_id,
            &engine::items::StickerCraftRequest {
                stickers: vec![engine::items::StickerLineRequest {
                    sku: "sticker-34_stack".to_string(),
                    qty,
                }],
            },
            now,
        )
        .expect("apply stickers");
}
