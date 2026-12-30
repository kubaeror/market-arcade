//! `GET /api/health` (liveness) and `GET /api/ready` (readiness).

use std::sync::atomic::Ordering;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::dto::{
    DatabaseStatus, HealthResponse, PersistenceStatus, ReadyDatabaseStatus, ReadyResponse,
    WriterLockStatus,
};
use crate::runtime::{DatabaseHealth, StoreMode, WriterLockStatus as RuntimeWriterLockStatus};
use crate::state::AppState;

/// Process liveness plus database reachability. Always returns HTTP 200 while
/// the process serves requests; use `/api/ready` for load-balancer/container
/// readiness decisions.
pub async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    let database = match state.database_health().await {
        DatabaseHealth::Ok => DatabaseStatus::Ok,
        DatabaseHealth::Unavailable | DatabaseHealth::NotConfigured => DatabaseStatus::Unavailable,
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
/// reachable, the most recent snapshot save succeeded, the PostgreSQL writer
/// guard is healthy (when applicable) and the catch-up worker has not wedged a
/// session; HTTP 503 with a structured body otherwise. Probes run concurrently
/// under bounded timeouts.
pub async fn ready(State(state): State<AppState>) -> (StatusCode, Json<ReadyResponse>) {
    let store = match state.store_mode() {
        StoreMode::Postgres => "postgres",
        StoreMode::Memory => "memory",
    };
    // Run both bounded probes concurrently so worst-case readiness latency is
    // ~one probe budget (2 s), leaving margin under the 5 s Compose healthcheck
    // timeout even when both the pool and the writer-lock connection hang.
    let (database, writer_lock) = tokio::join!(
        async {
            match state.database_health().await {
                DatabaseHealth::Ok => ReadyDatabaseStatus::Ok,
                DatabaseHealth::Unavailable => ReadyDatabaseStatus::Unavailable,
                DatabaseHealth::NotConfigured => ReadyDatabaseStatus::NotConfigured,
            }
        },
        async {
            match state.writer_lock_status().await {
                RuntimeWriterLockStatus::Ok => WriterLockStatus::Ok,
                RuntimeWriterLockStatus::Lost => WriterLockStatus::Lost,
                RuntimeWriterLockStatus::NotApplicable => WriterLockStatus::NotApplicable,
            }
        }
    );
    let persistence = if state.last_persistence_failed.load(Ordering::SeqCst) {
        PersistenceStatus::Failed
    } else {
        PersistenceStatus::Ok
    };
    let catchup_failed = state.catchup_failed.load(Ordering::SeqCst);
    let database_ok = database != ReadyDatabaseStatus::Unavailable;
    let persistence_ok = persistence == PersistenceStatus::Ok;
    let writer_lock_ok = writer_lock != WriterLockStatus::Lost;
    let catchup_ok = !catchup_failed;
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
    if !catchup_ok {
        reasons.push("catchup_worker_failed");
    }
    let ready = database_ok && persistence_ok && writer_lock_ok && catchup_ok;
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
