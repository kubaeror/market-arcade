//! Shared Axum application state and snapshot persistence helpers.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::extract::FromRef;
use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::content::config::GameConfig;
use engine::world::World;
use persistence::{StoredWorld, WorldStore};
use serde_json::Value;
use sqlx::PgPool;
use tokio::sync::{Mutex, broadcast};

use crate::error::ApiError;

/// Whole-second-free real UTC clock in milliseconds since the Unix epoch.
#[must_use]
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
        .unwrap_or(0)
}

/// Cloneable state shared by every request and background task.
#[derive(Clone)]
pub struct AppState {
    /// Snapshot store (PostgreSQL or in-memory).
    pub store: Arc<dyn WorldStore>,
    /// Parsed catalog (`data/catalog.json`).
    pub catalog: Arc<Catalog>,
    /// Parsed content bundle (`data/content/*.json`).
    pub content: Arc<ContentBundle>,
    /// Parsed config anchors.
    pub config: Arc<GameConfig>,
    /// The single world behind an async mutex.
    pub world: Arc<Mutex<World>>,
    /// SSE broadcast channel of JSON event payloads.
    pub events: broadcast::Sender<Value>,
    /// Optional PostgreSQL pool for `/api/health`.
    pub db: Option<PgPool>,
    /// Root data directory (`DATA_DIR`).
    pub data_dir: PathBuf,
    /// Allowlisted image filenames served from `DATA_DIR/images`.
    pub allowed_images: Arc<BTreeSet<String>>,
    /// Constant-time compared operator bearer key.
    pub operator_key: Arc<String>,
    /// HMAC key for the signed `vault_session` cookie.
    pub session_secret: Arc<Vec<u8>>,
    /// Server crate version reported by `/api/health`.
    pub version: &'static str,
    /// Serializes snapshot saves so revisions persist in order.
    pub save_lock: Arc<Mutex<()>>,
    /// Revision of the last successfully persisted snapshot.
    pub last_saved_revision: Arc<AtomicU64>,
}

impl AppState {
    /// Broadcasts an SSE event payload; ignored when no clients are connected.
    pub fn broadcast(&self, event: Value) {
        let _ = self.events.send(event);
    }

    /// Persists the current world snapshot when its revision is newer than the
    /// last saved one. Saves are serialized through `save_lock`.
    ///
    /// # Errors
    ///
    /// Returns a structured `500 persistence_failed` error when the snapshot
    /// cannot be serialized or written.
    pub async fn persist_world(&self) -> Result<u64, ApiError> {
        let _guard = self.save_lock.lock().await;
        let (revision, snapshot) = {
            let world = self.world.lock().await;
            if world.revision <= self.last_saved_revision.load(Ordering::SeqCst) {
                return Ok(world.revision);
            }
            let value = world.to_snapshot_value().map_err(|err| {
                ApiError::new(
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "persistence_failed",
                    err.to_string(),
                )
            })?;
            let snapshot = StoredWorld::from_world_value(value, now_ms()).map_err(|err| {
                ApiError::new(
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "persistence_failed",
                    err.to_string(),
                )
            })?;
            (world.revision, snapshot)
        };
        self.store.save(snapshot).await.map_err(|err| {
            ApiError::new(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "persistence_failed",
                err.to_string(),
            )
        })?;
        self.last_saved_revision.store(revision, Ordering::SeqCst);
        Ok(revision)
    }

    /// Replaces the world (operator reset): swaps the in-memory world, clears
    /// the stored row and saves the new snapshot.
    ///
    /// # Errors
    ///
    /// Returns a structured error when serialization or the store fails.
    pub async fn replace_world(&self, new_world: World) -> Result<u64, ApiError> {
        let _guard = self.save_lock.lock().await;
        let (revision, snapshot) = {
            let mut world = self.world.lock().await;
            *world = new_world;
            let value = world.to_snapshot_value().map_err(|err| {
                ApiError::new(
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "persistence_failed",
                    err.to_string(),
                )
            })?;
            let snapshot = StoredWorld::from_world_value(value, now_ms()).map_err(|err| {
                ApiError::new(
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "persistence_failed",
                    err.to_string(),
                )
            })?;
            (world.revision, snapshot)
        };
        self.store.clear().await.map_err(|err| {
            ApiError::new(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "persistence_failed",
                err.to_string(),
            )
        })?;
        self.store.save(snapshot).await.map_err(|err| {
            ApiError::new(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "persistence_failed",
                err.to_string(),
            )
        })?;
        self.last_saved_revision.store(revision, Ordering::SeqCst);
        Ok(revision)
    }
}

impl FromRef<AppState> for Arc<Catalog> {
    fn from_ref(state: &AppState) -> Self {
        Arc::clone(&state.catalog)
    }
}
