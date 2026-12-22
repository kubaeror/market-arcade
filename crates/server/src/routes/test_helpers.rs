//! Non-production test helpers under `/api/test/*`.
//!
//! Registered only when the server starts with `TEST_HELPERS=1`; in every
//! other configuration the routes do not exist (unknown-route `404`). These
//! endpoints let the E2E suite (Task 17) seed deterministic worlds quickly:
//! grant wallet funds, mint items/instances, advance ticks, force contact
//! unlock/trust, set active event kinds and backdate the clock so the next
//! session select performs offline catch-up. They never expose secrets.

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use domain::Wallet;
use domain::enums::{ContactId, LockKind};
use engine::codes::NewCode;
use engine::contacts::ContactTrustState;
use engine::progression::contacts::{contact_trust_threshold, unlock_contact};
use engine::progression::paths::{CAMPAIGN_LAST_CHAPTER, campaign_progress};
use engine::progression::state::QuestStatus;
use serde::Deserialize;
use serde_json::json;

use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::state::{AppState, now_ms};

/// Maximum ticks accepted by one `/api/test/ticks` call.
pub const MAX_TEST_TICKS: u64 = 5_000;
/// Maximum units/instances minted by one `/api/test/items` call.
pub const MAX_TEST_ITEMS: u64 = 1_000;
/// Maximum real-time offset accepted by `/api/test/fast-forward`.
pub const MAX_TEST_OFFSET_MS: i64 = 30 * 86_400_000;

/// Builds the helper sub-router (only merged when `TEST_HELPERS=1`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/test/funds", post(grant_funds))
        .route("/test/items", post(grant_items))
        .route("/test/ticks", post(advance_ticks))
        .route("/test/contacts", post(set_contact))
        .route("/test/events", post(set_events))
        .route("/test/armory", post(grant_armory_credits_route))
        .route("/test/campaign", post(set_campaign))
        .route("/test/quests", post(set_quest_state))
        .route("/test/fast-forward", post(fast_forward))
        .route("/test/status", get(test_status))
}

fn disabled() -> ApiError {
    ApiError::not_found()
}

fn ensure_enabled(state: &AppState) -> Result<(), ApiError> {
    if state.test_helpers {
        Ok(())
    } else {
        Err(disabled())
    }
}

fn require_profile(world: &engine::world::World, profile_id: &str) -> Result<(), ApiError> {
    let profile = world.profile(profile_id).ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "profile_not_found",
            "Profile not found",
        )
    })?;
    if profile.retired {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "profile_retired",
            "Profile is retired",
        ));
    }
    Ok(())
}

/// Body for `POST /api/test/funds`.
#[derive(Debug, Deserialize)]
pub struct GrantFundsRequest {
    /// Target profile id.
    pub profile_id: String,
    /// Wallet key (`market` or `vault`).
    pub wallet: String,
    /// Amount to credit in USD cents (positive).
    pub amount_cents: i64,
}

async fn grant_funds(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<GrantFundsRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_enabled(&state)?;
    let wallet = Wallet::parse(&request.wallet).map_err(ApiError::from)?;
    let now = now_ms();
    let ((code, market_cents, vault_cents), revision, _) = state
        .commit_mutation(|world| {
            require_profile(world, &request.profile_id)?;
            let mut serial = world.codes.len().saturating_add(1);
            let code = loop {
                let candidate = format!("TEST-{serial}");
                if !world.codes.contains_key(&candidate) {
                    break candidate;
                }
                serial = serial.saturating_add(1);
            };
            let new = NewCode {
                code: Some(code),
                wallet,
                amount_cents: request.amount_cents,
                max_redemptions: Some(1),
                per_profile_once: Some(true),
                expires_at_ms: None,
                note: Some("test helper grant".to_string()),
            };
            let created = world.create_code(&new, now).map_err(ApiError::from)?;
            world
                .redeem_code(&created.code, &request.profile_id, now)
                .map_err(ApiError::from)?;
            let profile = world.profile(&request.profile_id).ok_or_else(|| {
                ApiError::new(
                    StatusCode::NOT_FOUND,
                    "profile_not_found",
                    "Profile not found",
                )
            })?;
            Ok((
                created.code,
                profile.balances.market_cents,
                profile.balances.vault_cents,
            ))
        })
        .await?;
    state.broadcast(json!({
        "type": "revision",
        "revision": revision,
        "reason": "test_funds",
        "profile_id": request.profile_id,
    }));
    Ok(Json(json!({
        "revision": revision,
        "profile_id": request.profile_id,
        "code": code,
        "wallet": request.wallet,
        "amount_cents": request.amount_cents,
        "market_cents": market_cents,
        "vault_cents": vault_cents,
    })))
}

/// Body for `POST /api/test/items`.
#[derive(Debug, Deserialize)]
pub struct GrantItemsRequest {
    /// Target profile id.
    pub profile_id: String,
    /// Catalog SKU to mint.
    pub sku: String,
    /// Stack quantity or number of unique instances (default 1).
    #[serde(default)]
    pub quantity: Option<u64>,
    /// Optional total cost basis (stacks) or per-instance basis (unique).
    #[serde(default)]
    pub cost_basis_cents: Option<i64>,
    /// Optional float in micro-units for unique instances.
    #[serde(default)]
    pub float_micro: Option<i64>,
    /// Optional explicit wear code for unique instances.
    #[serde(default)]
    pub wear: Option<String>,
    /// Optional explicit edition code for unique instances.
    #[serde(default)]
    pub edition: Option<String>,
    /// When true, mint locked with a 6-hour reward lock.
    #[serde(default)]
    pub locked: Option<bool>,
}

#[allow(clippy::too_many_lines)]
async fn grant_items(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<GrantItemsRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_enabled(&state)?;
    let quantity = request.quantity.unwrap_or(1);
    if quantity == 0 || quantity > MAX_TEST_ITEMS {
        return Err(ApiError::bad_request(
            "invalid_qty",
            format!("quantity must be between 1 and {MAX_TEST_ITEMS}"),
        ));
    }
    let ((stack_ids, instance_ids), revision, _) = state
        .commit_mutation(|world| {
            require_profile(world, &request.profile_id)?;
            let meta = world.catalog.sku(&request.sku).cloned().ok_or_else(|| {
                ApiError::new(StatusCode::NOT_FOUND, "sku_not_found", "Unknown SKU")
            })?;
            let lock = request.locked.unwrap_or(false).then(|| {
                (
                    world
                        .world_time_ms
                        .saturating_add(i64::try_from(world.rules.reward_lock_ms).unwrap_or(0)),
                    LockKind::Reward,
                )
            });
            let mut stack_ids = Vec::new();
            let mut instance_ids = Vec::new();
            if meta.stackable {
                let total_basis = match request.cost_basis_cents {
                    Some(value) if value >= 0 => value,
                    Some(_) => {
                        return Err(ApiError::bad_request(
                            "invalid_amount",
                            "cost_basis_cents must not be negative",
                        ));
                    }
                    None => meta
                        .seed_price_cents
                        .saturating_mul(i64::try_from(quantity).unwrap_or(i64::MAX)),
                };
                let stack_id = world
                    .mint_stack(
                        &request.profile_id,
                        &request.sku,
                        quantity,
                        total_basis,
                        "test_helper",
                        lock.map(|(unlock, _)| unlock),
                        lock.map(|(_, kind)| kind),
                    )
                    .map_err(ApiError::from)?;
                stack_ids.push(stack_id);
            } else {
                let min = meta.min_float_micro.unwrap_or(0);
                let max = meta.max_float_micro.unwrap_or(1_000_000);
                let default_float = min.saturating_add(max.saturating_sub(min) / 2);
                let float = request
                    .float_micro
                    .unwrap_or(default_float)
                    .clamp(min.max(0), max.clamp(0, 1_000_000));
                let basis = match request.cost_basis_cents {
                    Some(value) if value >= 0 => value,
                    Some(_) => {
                        return Err(ApiError::bad_request(
                            "invalid_amount",
                            "cost_basis_cents must not be negative",
                        ));
                    }
                    None => meta.seed_price_cents.max(0),
                };
                for _ in 0..quantity {
                    let instance_id = world
                        .mint_instance(
                            &request.profile_id,
                            &request.sku,
                            float,
                            request.wear.clone().or_else(|| meta.wear.clone()),
                            request.edition.clone().or_else(|| meta.edition.clone()),
                            basis,
                            "test_helper",
                            lock.map(|(unlock, _)| unlock),
                            lock.map(|(_, kind)| kind),
                        )
                        .map_err(ApiError::from)?;
                    instance_ids.push(instance_id);
                }
            }
            world.revision = world.revision.saturating_add(1);
            Ok((stack_ids, instance_ids))
        })
        .await?;
    state.broadcast(json!({
        "type": "revision",
        "revision": revision,
        "reason": "test_items",
        "profile_id": request.profile_id,
    }));
    Ok(Json(json!({
        "revision": revision,
        "profile_id": request.profile_id,
        "sku": request.sku,
        "quantity": quantity,
        "stack_ids": stack_ids,
        "instance_ids": instance_ids,
    })))
}

/// Body for `POST /api/test/ticks`.
#[derive(Debug, Deserialize)]
pub struct AdvanceTicksRequest {
    /// Number of game ticks to process (1..=5000).
    pub ticks: u64,
}

async fn advance_ticks(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<AdvanceTicksRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_enabled(&state)?;
    if request.ticks == 0 || request.ticks > MAX_TEST_TICKS {
        return Err(ApiError::bad_request(
            "invalid_ticks",
            format!("ticks must be between 1 and {MAX_TEST_TICKS}"),
        ));
    }
    let ((world_time_ms, ticks_processed), revision, _) = state
        .commit_mutation(|world| {
            let summary = world.advance_ticks(request.ticks);
            Ok((summary.world_time_ms, world.ticks_processed))
        })
        .await?;
    state.broadcast(json!({
        "type": "tick",
        "revision": revision,
        "world_time_ms": world_time_ms,
        "ticks": request.ticks,
        "reason": "test_ticks",
    }));
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "ticks": request.ticks,
        "ticks_processed": ticks_processed,
    })))
}

/// Body for `POST /api/test/contacts`.
#[derive(Debug, Deserialize)]
pub struct SetContactRequest {
    /// Target profile id.
    pub profile_id: String,
    /// Contact id (`mara_voss`, `cipher_nowak`, …).
    pub contact: String,
    /// Desired trust level (1–5); unlocks the contact if needed.
    pub level: u8,
}

async fn set_contact(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<SetContactRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_enabled(&state)?;
    if !(1..=5).contains(&request.level) {
        return Err(ApiError::bad_request(
            "invalid_trust_level",
            "level must be between 1 and 5",
        ));
    }
    let contact = ContactId::parse(&request.contact).map_err(ApiError::from)?;
    let now = now_ms();
    let (xp, revision, _) = state
        .commit_mutation(|world| {
            require_profile(world, &request.profile_id)?;
            if !world.contact_level(&request.profile_id, contact).1 {
                unlock_contact(world, &request.profile_id, contact, "test_helper", now);
            }
            let threshold =
                contact_trust_threshold(world, &request.profile_id, contact, request.level)
                    .unwrap_or(0)
                    .max(0);
            let profile = world.profile_mut(&request.profile_id).ok_or_else(|| {
                ApiError::new(
                    StatusCode::NOT_FOUND,
                    "profile_not_found",
                    "Profile not found",
                )
            })?;
            let entry = profile
                .contacts
                .entry(contact)
                .or_insert(ContactTrustState {
                    xp: 0,
                    level: 1,
                    unlocked: true,
                });
            entry.unlocked = true;
            entry.level = request.level;
            entry.xp = threshold;
            let xp = entry.xp;
            world.revision = world.revision.saturating_add(1);
            Ok(xp)
        })
        .await?;
    state.broadcast(json!({
        "type": "revision",
        "revision": revision,
        "reason": "test_contact",
        "profile_id": request.profile_id,
    }));
    Ok(Json(json!({
        "revision": revision,
        "profile_id": request.profile_id,
        "contact": contact.as_str(),
        "level": request.level,
        "xp": xp,
        "unlocked": true,
    })))
}

/// Body for `POST /api/test/events`.
#[derive(Debug, Deserialize)]
pub struct SetEventsRequest {
    /// Active event kinds (replaces the current set; `[]` clears).
    pub kinds: Vec<String>,
}

async fn set_events(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<SetEventsRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_enabled(&state)?;
    if request.kinds.len() > 64
        || request.kinds.iter().any(|kind| {
            kind.trim().is_empty()
                || kind.chars().count() > 64
                || kind.chars().any(char::is_control)
        })
    {
        return Err(ApiError::bad_request(
            "invalid_event_kinds",
            "kinds must be at most 64 non-empty printable strings of 64 characters",
        ));
    }
    let (kinds, revision, _) = state
        .commit_mutation(|world| {
            world.set_active_event_kinds(&request.kinds);
            Ok(world.active_event_kinds())
        })
        .await?;
    state.broadcast(json!({
        "type": "revision",
        "revision": revision,
        "reason": "test_events",
    }));
    Ok(Json(json!({
        "revision": revision,
        "kinds": kinds,
    })))
}

/// Body for `POST /api/test/armory`.
#[derive(Debug, Deserialize)]
pub struct GrantArmoryRequest {
    /// Target profile id.
    pub profile_id: String,
    /// Credits to grant (`1..=10_000`).
    pub credits: u64,
}

async fn grant_armory_credits_route(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<GrantArmoryRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_enabled(&state)?;
    if request.credits == 0 || request.credits > 10_000 {
        return Err(ApiError::bad_request(
            "invalid_credits",
            "credits must be between 1 and 10000",
        ));
    }
    let now = now_ms();
    let (credits, revision, _) = state
        .commit_mutation(|world| {
            require_profile(world, &request.profile_id)?;
            engine::progression::armory::grant_armory_credits(
                world,
                &request.profile_id,
                request.credits,
                "test_helper",
                now,
            );
            world.revision = world.revision.saturating_add(1);
            Ok(world.armory_credits_for(&request.profile_id))
        })
        .await?;
    state.broadcast(json!({
        "type": "revision",
        "revision": revision,
        "reason": "test_armory",
        "profile_id": request.profile_id,
    }));
    Ok(Json(json!({
        "revision": revision,
        "profile_id": request.profile_id,
        "credits": credits,
    })))
}

/// Body for `POST /api/test/campaign`.
#[derive(Debug, Deserialize)]
pub struct SetCampaignRequest {
    /// Target profile id.
    pub profile_id: String,
    /// Mark shared campaign quests in chapters `1..=chapter` as claimed.
    pub chapter: u8,
}

async fn set_campaign(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<SetCampaignRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_enabled(&state)?;
    if !(1..=CAMPAIGN_LAST_CHAPTER).contains(&request.chapter) {
        return Err(ApiError::bad_request(
            "invalid_chapter",
            format!("chapter must be between 1 and {CAMPAIGN_LAST_CHAPTER}"),
        ));
    }
    let ((campaign, world_time_ms), revision, _) = state
        .commit_mutation(|world| {
            require_profile(world, &request.profile_id)?;
            let quest_ids: Vec<String> = world
                .progression
                .content
                .quests
                .values()
                .filter(|quest| {
                    quest.category == "campaign"
                        && quest.path.is_none()
                        && quest
                            .chapter
                            .is_some_and(|chapter| chapter <= request.chapter)
                })
                .map(|quest| quest.id.clone())
                .collect();
            if quest_ids.is_empty() {
                return Err(ApiError::bad_request(
                    "invalid_chapter",
                    "no shared campaign quests exist for that chapter",
                ));
            }
            let world_time_ms = world.world_time_ms;
            let progression = world
                .ensure_progression_mut(&request.profile_id)
                .map_err(ApiError::from)?;
            for quest_id in quest_ids {
                let record = progression.quests.entry(quest_id).or_default();
                record.status = QuestStatus::Claimed;
                record.objectives_done = true;
                record.completed_at_ms.get_or_insert(world_time_ms);
                record.claimed_at_ms.get_or_insert(world_time_ms);
            }
            world.revision = world.revision.saturating_add(1);
            Ok((campaign_progress(world, &request.profile_id), world_time_ms))
        })
        .await?;
    state.broadcast(json!({
        "type": "revision",
        "revision": revision,
        "reason": "test_campaign",
        "profile_id": request.profile_id,
    }));
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "profile_id": request.profile_id,
        "current_chapter": campaign.current_chapter,
        "current_act": campaign.current_act,
        "completed_chapters": campaign.completed_chapters,
        "paths_unlocked": campaign.paths_unlocked,
        "legacy_unlocked": campaign.legacy_unlocked,
    })))
}

/// Body for `POST /api/test/quests`.
#[derive(Debug, Deserialize)]
pub struct SetQuestStateRequest {
    /// Target profile id.
    pub profile_id: String,
    /// Quest id from the content pack.
    pub quest_id: String,
    /// Desired record status: `available`, `active`, `completed` or `choice_required`.
    pub status: String,
}

async fn set_quest_state(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<SetQuestStateRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_enabled(&state)?;
    let status = match request.status.as_str() {
        "available" => QuestStatus::Available,
        "active" => QuestStatus::Active,
        "completed" => QuestStatus::Completed,
        "choice_required" => QuestStatus::ChoiceRequired,
        _ => {
            return Err(ApiError::bad_request(
                "invalid_quest_status",
                "status must be available, active, completed or choice_required",
            ));
        }
    };
    let ((world_time_ms, campaign), revision, _) = state
        .commit_mutation(|world| {
            require_profile(world, &request.profile_id)?;
            if !world
                .progression
                .content
                .quests
                .contains_key(&request.quest_id)
            {
                return Err(ApiError::new(
                    StatusCode::NOT_FOUND,
                    "quest_not_found",
                    "Quest not found",
                ));
            }
            let world_time_ms = world.world_time_ms;
            let progression = world
                .ensure_progression_mut(&request.profile_id)
                .map_err(ApiError::from)?;
            let record = progression
                .quests
                .entry(request.quest_id.clone())
                .or_default();
            record.status = status;
            let done = matches!(status, QuestStatus::Completed | QuestStatus::ChoiceRequired);
            record.objectives_done = done;
            match status {
                QuestStatus::Completed | QuestStatus::ChoiceRequired => {
                    record.completed_at_ms.get_or_insert(world_time_ms);
                }
                QuestStatus::Active => {
                    record.accepted_at_ms.get_or_insert(world_time_ms);
                    record.completed_at_ms = None;
                    record.claimed_at_ms = None;
                }
                _ => {}
            }
            world.revision = world.revision.saturating_add(1);
            Ok((world_time_ms, campaign_progress(world, &request.profile_id)))
        })
        .await?;
    state.broadcast(json!({
        "type": "revision",
        "revision": revision,
        "reason": "test_quest_state",
        "profile_id": request.profile_id,
    }));
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "profile_id": request.profile_id,
        "quest_id": request.quest_id,
        "status": request.status,
        "current_chapter": campaign.current_chapter,
        "paths_unlocked": campaign.paths_unlocked,
    })))
}

/// Body for `POST /api/test/fast-forward`.
#[derive(Debug, Deserialize)]
pub struct FastForwardRequest {
    /// Milliseconds of real time to pretend elapsed (next select catches up).
    #[serde(default)]
    pub offset_ms: Option<i64>,
    /// Convenience: offset in game ticks at offline x1 (or at the active speed).
    #[serde(default)]
    pub ticks: Option<u64>,
}

async fn fast_forward(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<FastForwardRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_enabled(&state)?;
    let ((world_time_ms, offset_ms, last_clock_real_ms), revision, _) = state
        .commit_mutation(|world| {
            if world.active_session.is_some() {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "session_active",
                    "Leave the active session before fast-forwarding the clock",
                ));
            }
            let tick_ms = world.rules.tick_ms.max(1);
            let offset = match (request.offset_ms, request.ticks) {
                (Some(offset), None) => offset,
                (None, Some(ticks)) => i64::try_from(ticks)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(tick_ms),
                (None, None) => {
                    return Err(ApiError::bad_request(
                        "invalid_offset",
                        "Provide offset_ms or ticks",
                    ));
                }
                (Some(_), Some(_)) => {
                    return Err(ApiError::bad_request(
                        "invalid_offset",
                        "Provide only one of offset_ms or ticks",
                    ));
                }
            };
            if offset <= 0 || offset > MAX_TEST_OFFSET_MS {
                return Err(ApiError::bad_request(
                    "invalid_offset",
                    format!("offset must be between 1 and {MAX_TEST_OFFSET_MS} ms"),
                ));
            }
            world.last_clock_real_ms = world.last_clock_real_ms.saturating_sub(offset).max(0);
            Ok((world.world_time_ms, offset, world.last_clock_real_ms))
        })
        .await?;
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "offset_ms": offset_ms,
        "last_clock_real_ms": last_clock_real_ms,
    })))
}

async fn test_status(State(state): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_enabled(&state)?;
    let world = state.world.lock().await;
    Ok(Json(json!({
        "enabled": true,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "ticks_processed": world.ticks_processed,
        "profile_count": world.profiles.len(),
        "active_profile_id": world.active_session.as_ref().map(|s| s.profile_id.clone()),
        "active_event_kinds": world.active_event_kinds(),
    })))
}
