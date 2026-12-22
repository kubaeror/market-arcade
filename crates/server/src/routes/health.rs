//! `GET /api/health` (liveness) and `GET /api/ready` (readiness).

use std::sync::atomic::Ordering;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::dto::{
    DatabaseStatus, HealthResponse, PersistenceStatus, ReadyDatabaseStatus, ReadyResponse,
    WriterLockStatus,
};
use crate::state::AppState;

/// Process liveness plus database reachability. Always returns HTTP 200 while
/// the process serves requests; use `/api/ready` for load-balancer/container
/// readiness decisions.
pub async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    let database = match &state.db {
        Some(pool) if persistence::db::is_healthy(pool).await => DatabaseStatus::Ok,
        _ => DatabaseStatus::Unavailable,
    };
    Json(HealthResponse {
        status: "ok",
        version: state.version,
        database,
        catalog_version: state.catalog.catalog_version.clone(),
        content_version: state.content.content_version.clone(),
        catalog_counts: state.catalog.counts(),
        content_counts: state.content.counts,
    })
}

/// Readiness probe: HTTP 200 only when the configured store/database is
/// reachable and the most recent snapshot save succeeded; HTTP 503 with a
/// structured body otherwise.
pub async fn ready(State(state): State<AppState>) -> (StatusCode, Json<ReadyResponse>) {
    let store = if state.db.is_some() {
        "postgres"
    } else {
        "memory"
    };
    let database = match &state.db {
        Some(pool) if persistence::db::is_healthy(pool).await => ReadyDatabaseStatus::Ok,
        Some(_) => ReadyDatabaseStatus::Unavailable,
        None => ReadyDatabaseStatus::NotConfigured,
    };
    let persistence = if state.last_persistence_failed.load(Ordering::SeqCst) {
        PersistenceStatus::Failed
    } else {
        PersistenceStatus::Ok
    };
    let writer_lock = match &state.writer_guard {
        Some(guard) if guard.check_health().await.is_ok() => WriterLockStatus::Ok,
        Some(_) => WriterLockStatus::Lost,
        None => WriterLockStatus::NotApplicable,
    };
    let database_ok = database != ReadyDatabaseStatus::Unavailable;
    let persistence_ok = persistence == PersistenceStatus::Ok;
    let writer_lock_ok = writer_lock != WriterLockStatus::Lost;
    let mut reasons: Vec<&str> = Vec::new();
    if !database_ok {
        reasons.push("database_unavailable");
    }
    if !persistence_ok {
        reasons.push("persistence_failed");
    }
    if !writer_lock_ok {
        reasons.push("writer_lock_lost");
    }
    let ready = database_ok && persistence_ok && writer_lock_ok;
    let response = ReadyResponse {
        status: if ready { "ready" } else { "not_ready" },
        ready,
        version: state.version,
        store,
        database,
        persistence,
        writer_lock,
        reason: (!reasons.is_empty()).then(|| reasons.join(",")),
    };
    let status = if ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (status, Json(response))
}
