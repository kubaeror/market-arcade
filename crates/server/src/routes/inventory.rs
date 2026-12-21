//! Task 6 inventory routes: registration plus shared locker DTO helpers.

mod list;
mod tools;
mod watchlist;

use axum::Router;
use axum::routing::{delete, get, post, put};

use crate::dto::LockerDto;
use crate::state::AppState;
use engine::profile::Locker;

/// Inventory sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/inventory", get(list::inventory))
        .route("/inventory/groups", get(list::inventory_groups))
        .route("/inventory/lockers", post(tools::create_locker))
        .route(
            "/inventory/lockers/{id}",
            axum::routing::patch(tools::update_locker).delete(tools::delete_locker),
        )
        .route("/inventory/move", post(tools::move_inventory))
        .route(
            "/inventory/rules",
            get(tools::list_rules).post(tools::create_rule),
        )
        .route(
            "/inventory/rules/{id}",
            put(tools::update_rule).delete(tools::delete_rule),
        )
        .route("/inventory/rules/reorder", post(tools::reorder_rules))
        .route("/inventory/rules/apply", post(tools::apply_rules))
        .route(
            "/inventory/watchlist",
            post(watchlist::toggle_inventory_watchlist),
        )
        .route(
            "/watchlist",
            get(watchlist::get_watchlist).post(watchlist::toggle_watchlist),
        )
        .route(
            "/watchlist/alerts",
            get(watchlist::get_price_alerts).post(watchlist::set_price_alert),
        )
        .route(
            "/watchlist/alerts/{sku}",
            delete(watchlist::remove_price_alert),
        )
        .route("/watchlist/{sku}", delete(watchlist::remove_watchlist))
}

pub(super) fn locker_dto(locker: &Locker) -> LockerDto {
    LockerDto {
        id: locker.id.clone(),
        name: locker.name.clone(),
        icon: locker.icon.clone(),
        color: locker.color.clone(),
    }
}

pub(super) fn locker_dtos(world: &engine::world::World, profile_id: &str) -> Vec<LockerDto> {
    world
        .profile(profile_id)
        .map(|profile| profile.lockers.iter().map(locker_dto).collect())
        .unwrap_or_default()
}
