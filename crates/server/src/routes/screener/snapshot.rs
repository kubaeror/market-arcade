use std::collections::BTreeMap;
use std::sync::Arc;

use engine::valuation::{TopOfBookSnapshot, mul_div_sat};
use engine::world::World;

use crate::dto::screener::ScreenerRow;
use crate::error::ApiError;
use crate::http_cache::EtagBuilder;
use crate::state::AppState;

use super::TOP_VOLUME;
use super::evaluate::compare_rows;
use super::query::{Condition, ParsedQuery, ScreenQuery};

fn build_snapshot(
    state: &AppState,
    world: &World,
    viewer: Option<&str>,
) -> Result<(Vec<ScreenerRow>, usize), ApiError> {
    let index = state.catalog_lookup();
    let books = TopOfBookSnapshot::new(&world.market, viewer);
    let newest_listed = crate::routes::market::read_list::newest_listed_by_sku(world);
    let consensus = world.analyst_consensus_summaries(world.world_time_ms);
    let consensus_count = consensus.len();
    let consensus_by_sku: BTreeMap<&str, _> = consensus
        .iter()
        .map(|snapshot| (snapshot.sku.as_str(), snapshot))
        .collect();
    let mut rows = Vec::with_capacity(state.catalog.skus.len());
    for sku in &state.catalog.skus {
        if !world.is_sku_tradable(&sku.id) {
            continue;
        }
        let quote = world
            .quote_screener_core_with_book(&sku.id, viewer, &books)
            .map_err(ApiError::from)?;
        let discount_vs_reference_bps = quote.best_ask_cents.and_then(|ask| {
            if quote.reference_price_cents > 0 {
                Some(mul_div_sat(
                    quote.reference_price_cents.saturating_sub(ask),
                    10_000,
                    quote.reference_price_cents,
                ))
            } else {
                None
            }
        });
        let category = index.category(sku.category.as_str());
        let rarity = index.rarity(sku.rarity.as_str());
        let market_demand_bps = world
            .vault
            .skus
            .get(&sku.id)
            .map_or(10_000, |sku_state| sku_state.demand_bps);
        let intake_state = world.vault_effective_intake_state(&sku.id);
        let consensus_row = consensus_by_sku.get(sku.id.as_str()).copied();
        rows.push(ScreenerRow {
            sku: sku.id.clone(),
            name: sku.display_name.clone(),
            image: sku.image.clone(),
            category: sku.category.clone(),
            category_name: category
                .map_or_else(|| sku.category.clone(), |entry| entry.name.clone()),
            rarity: sku.rarity.clone(),
            rarity_name: rarity.map_or_else(|| sku.rarity.clone(), |entry| entry.name.clone()),
            rarity_color: rarity.map_or_else(|| "#8b8b8b".to_string(), |entry| entry.color.clone()),
            price_cents: Some(quote.best_ask_cents.unwrap_or(quote.reference_price_cents)),
            reference_price_cents: quote.reference_price_cents,
            fvm_cents: quote.fvm_cents,
            discount_vs_reference_bps,
            spread_bps: quote.spread_bps,
            change_24h_bps: quote.change_24h_bps,
            change_7d_bps: quote.change_7d_bps,
            volume_24h_gross_cents: quote.volume_24h_gross_cents,
            demand_label: World::demand_label(market_demand_bps).to_string(),
            demand_score_bps: market_demand_bps,
            confidence_bps: quote.confidence_bps,
            intake_state: intake_state.as_str().to_string(),
            vault_demand_label: Some(World::demand_label(market_demand_bps).to_string()),
            consensus_median_target_cents: consensus_row.map(|row| row.median_target_cents),
            consensus_expected_change_bps: consensus_row.map(|row| row.expected_change_bps),
            consensus_bullish_bps: consensus_row.map(|row| row.bullish_bps),
            consensus_confidence_bps: consensus_row.map(|row| row.confidence_bps),
            consensus_low_target_cents: consensus_row.map(|row| row.low_target_cents),
            consensus_high_target_cents: consensus_row.map(|row| row.high_target_cents),
            best_ask_cents: quote.best_ask_cents,
            volume_24h_qty: quote.volume_24h_qty,
            newly_listed_at_ms: newest_listed
                .get(sku.id.as_str())
                .copied()
                .unwrap_or(i64::MIN),
        });
    }
    rows.sort_by(|a, b| compare_rows(a, b, TOP_VOLUME));
    Ok((rows, consensus_count))
}

fn canonical_conditions(conditions: &[Condition]) -> String {
    serde_json::to_string(
        &conditions
            .iter()
            .map(Condition::canonical)
            .collect::<Vec<_>>(),
    )
    .unwrap_or_default()
}

fn canonical_screens(screens: &[ScreenQuery]) -> String {
    serde_json::to_string(
        &screens
            .iter()
            .map(ScreenQuery::canonical)
            .collect::<Vec<_>>(),
    )
    .unwrap_or_default()
}

pub(super) fn screener_etag(
    state: &AppState,
    world: &World,
    viewer: Option<&str>,
    query: &ParsedQuery,
) -> String {
    EtagBuilder::new("screener")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .opt_field("viewer", viewer.map(str::to_string))
        .field("logic", query.logic.as_str())
        .field("conditions", canonical_conditions(&query.conditions))
        .opt_field("search", query.search.clone())
        .field("sort", query.sort.clone())
        .field("page", query.page.to_string())
        .field("per_page", query.per_page.to_string())
        .field("screens", canonical_screens(&query.screens))
        .finish()
}

pub(super) fn cached_snapshot(
    state: &AppState,
    world: &World,
    revision: u64,
    world_time_ms: i64,
    viewer: Option<&str>,
) -> Result<(Arc<Vec<ScreenerRow>>, usize), ApiError> {
    {
        let cache = state
            .screener_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(hit) = cache.get(revision, world_time_ms, viewer) {
            return Ok(hit);
        }
    }
    state.record_read_model_build();
    let (rows, consensus_count) = build_snapshot(state, world, viewer)?;
    let rows = Arc::new(rows);
    state
        .screener_cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(
            revision,
            world_time_ms,
            viewer,
            Arc::clone(&rows),
            consensus_count,
        );
    Ok((rows, consensus_count))
}
