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
/// reachable, the most recent snapshot save succeeded, the PostgreSQL writer
/// guard is healthy (when applicable) and the catch-up worker has not wedged a
/// session; HTTP 503 with a structured body otherwise. Probes run concurrently
/// under bounded timeouts.
pub async fn ready(State(state): State<AppState>) -> (StatusCode, Json<ReadyResponse>) {
    let store = if state.db.is_some() {
        "postgres"
    } else {
        "memory"
    };
    // Run both bounded probes concurrently so worst-case readiness latency is
    // ~one probe budget (2 s), leaving margin under the 5 s Compose healthcheck
    // timeout even when both the pool and the writer-lock connection hang.
    let (database, writer_lock) = tokio::join!(
        async {
            match &state.db {
                Some(pool) if persistence::db::is_healthy(pool).await => ReadyDatabaseStatus::Ok,
                Some(_) => ReadyDatabaseStatus::Unavailable,
                None => ReadyDatabaseStatus::NotConfigured,
            }
        },
        async {
            match &state.writer_guard {
                Some(guard) => {
                    let probe = tokio::time::timeout(
                        persistence::WRITER_HEALTH_TIMEOUT,
                        guard.check_health(),
                    )
                    .await;
                    if matches!(probe, Ok(Ok(()))) {
                        WriterLockStatus::Ok
                    } else {
                        WriterLockStatus::Lost
                    }
                }
                None => WriterLockStatus::NotApplicable,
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
