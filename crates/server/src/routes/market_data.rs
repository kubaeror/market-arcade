//! Public Market Data status: optional offline `PriceBook` availability,
//! provenance, applied version/hash, coverage/fallback counts and staleness.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::routing::get;

use crate::dto::{
    MarketDataStatusResponse, MarketMakerBackedStatusDto, MarketMakerStatusDto,
    PriceBookConfidenceCountsDto, PriceBookEntryCountsDto, PriceBookFallbackCountsDto,
    PriceBookSourceDto, PriceBookSupplyTierCountsDto,
};
use crate::state::{AppState, now_ms};

/// Public market-data sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new().route("/market-data/status", get(status))
}

/// `GET /api/market-data/status` — reports whether the optional offline
/// `PriceBook` artifact was loaded at boot, its provenance/fetch age/staleness,
/// the version/hash currently applied to the world snapshot, and coverage/
/// entry/fallback counts. Reports no secrets and never reads or reloads files
/// at request time (no runtime hot reload).
#[allow(clippy::too_many_lines)]
pub async fn status(State(state): State<AppState>) -> Json<MarketDataStatusResponse> {
    let now = now_ms();
    let (world_time_ms, revision, applied, market_maker, backed) = {
        let world = state.world.lock().await;
        (
            world.world_time_ms,
            world.revision,
            world.applied_pricebook.clone(),
            world.rules.market_maker.clone(),
            world.market_maker_summary(),
        )
    };
    let loaded = state.pricebook.as_deref();
    let coverage = loaded
        .map(|loaded| loaded.book.coverage)
        .or_else(|| applied.as_ref().map(|applied| applied.coverage));
    let entry_counts = if let Some(applied) = &*applied {
        PriceBookEntryCountsDto::from_coverage(
            coverage.unwrap_or(applied.coverage),
            applied.catalog_skus,
            applied.mapped_skus,
            applied.resolved_entries,
            applied.applied_live,
        )
    } else if let (Some(_loaded), Some(coverage)) = (loaded, coverage) {
        PriceBookEntryCountsDto::from_coverage(coverage, 0, 0, 0, 0)
    } else {
        PriceBookEntryCountsDto::default()
    };
    let fallback_counts = applied
        .as_ref()
        .map_or_else(PriceBookFallbackCountsDto::default, |applied| {
            applied.fallback_counts.into()
        });
    let confidence_counts =
        applied
            .as_ref()
            .map_or_else(PriceBookConfidenceCountsDto::default, |applied| {
                PriceBookConfidenceCountsDto {
                    pricebook_live_median: applied.applied_live,
                    catalog_heuristic_fallback: applied.fallback_counts.total(),
                }
            });
    let supply_tier_counts = applied
        .as_ref()
        .map_or_else(PriceBookSupplyTierCountsDto::default, |applied| {
            PriceBookSupplyTierCountsDto::from_counts(applied.supply_tier_counts)
        });
    let source = loaded
        .map(|loaded| PriceBookSourceDto::from(&loaded.book.source))
        .or_else(|| {
            applied
                .as_ref()
                .map(|applied| PriceBookSourceDto::from(&applied.source))
        });
    let fetched_at = loaded
        .map(|loaded| loaded.book.fetched_at.clone())
        .or_else(|| applied.as_ref().map(|applied| applied.fetched_at.clone()));
    // Deterministic game-time basis shared with the indicative engine: use the
    // applied artifact's fetched_at against stored world_time_ms (falling back
    // to the loaded artifact only when no PriceBook is applied in this world).
    let age_fetched_at = applied
        .as_ref()
        .map(|applied| applied.fetched_at.as_str())
        .or_else(|| loaded.map(|loaded| loaded.book.fetched_at.as_str()));
    let age_seconds = age_fetched_at
        .and_then(|fetched_at| engine::market::pricebook_age_ms(fetched_at, world_time_ms))
        .map(|age_ms| age_ms / 1_000);
    let is_stale = age_fetched_at
        .is_some_and(|fetched_at| engine::market::pricebook_is_stale_at(fetched_at, world_time_ms));
    let stale_after_seconds =
        u64::try_from(engine::market::PRICEBOOK_STALE_AFTER_MS / 1_000).unwrap_or(0);
    let up_to_date = match (loaded, applied.as_ref()) {
        (Some(loaded), Some(applied)) => {
            applied.sha256 == loaded.sha256
                && applied.pricebook_version == loaded.book.pricebook_version
        }
        _ => false,
    };
    let loaded_version = loaded.map(|loaded| loaded.book.pricebook_version.clone());
    let loaded_sha256 = loaded.map(|loaded| loaded.sha256.clone());
    let applied_version = applied
        .as_ref()
        .map(|applied| applied.pricebook_version.clone());
    let applied_sha256 = applied.as_ref().map(|applied| applied.sha256.clone());
    let applied_fetched_at = applied.as_ref().map(|applied| applied.fetched_at.clone());
    let applied_schema_version = applied.as_ref().map(|applied| applied.schema_version);
    Json(MarketDataStatusResponse {
        revision,
        world_time_ms,
        server_time_ms: now,
        available: loaded.is_some(),
        filename: crate::pricebook::PRICEBOOK_FILENAME.to_string(),
        loaded_version,
        loaded_sha256,
        source,
        fetched_at,
        applied_version,
        applied_sha256,
        applied_fetched_at,
        applied_schema_version,
        up_to_date,
        coverage,
        entry_counts,
        fallback_counts,
        confidence_counts,
        supply_tier_counts,
        age_seconds,
        stale: is_stale,
        stale_after_seconds,
        market_maker: MarketMakerStatusDto {
            enabled: market_maker.enabled,
            indicative_levels: market_maker.indicative_levels,
            executable: false,
            source: engine::market::INDICATIVE_SOURCE.to_string(),
            backed: MarketMakerBackedStatusDto {
                enabled: backed.enabled,
                source: engine::market::BACKED_MARKET_MAKER_SOURCE.to_string(),
                seeded: backed.seeded,
                actor_id: backed.actor_id,
                status: backed.status.as_str().to_string(),
                active_skus: backed.active_skus,
                open_orders: backed.open_orders,
                cash_cents: backed.cash_cents,
                escrow_cash_cents: backed.escrow_cash_cents,
                reserve_cents: backed.reserve_cents,
                inventory_value_cents: backed.inventory_value_cents,
                inventory_basis_cents: backed.inventory_basis_cents,
                exposure_cents: backed.exposure_cents,
                category_max_exposure_cents: backed.category_max_exposure_cents,
                drawdown_bps: backed.drawdown_bps,
                high_water_equity_cents: backed.high_water_equity_cents,
                equity_cents: backed.equity_cents,
                initial_capital_cents: backed.initial_capital_cents,
                requote_interval_ticks: backed.requote_interval_ticks,
                quote_ttl_ticks: backed.quote_ttl_ticks,
                last_requote_tick: backed.last_requote_tick,
            },
        },
    })
}
