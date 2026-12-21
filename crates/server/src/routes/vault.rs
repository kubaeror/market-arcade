//! Task 6 VAULT730 route registration. Read handlers live in `read`, trade
//! (checkout/buyback) handlers in `trade`.

mod campaigns;
mod read;
mod trade;

use axum::Router;
use axum::routing::{get, post};

use crate::state::AppState;

/// VAULT730 sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/vault/items", get(read::list_items))
        .route("/vault/items/{sku}", get(read::item_detail))
        .route("/vault/checkout/preview", post(trade::checkout_preview))
        .route("/vault/checkout", post(trade::checkout_execute))
        .route("/vault/cart/revalidate", post(trade::checkout_preview))
        .route("/vault/buyback/preview", post(trade::buyback_preview))
        .route("/vault/buyback", post(trade::buyback_execute))
        .route("/vault/intake", get(read::intake))
        .route("/vault/promos", get(campaigns::promos))
        .route("/vault/campaigns", get(campaigns::campaigns))
        .route("/vault/deals", get(campaigns::deals))
}
