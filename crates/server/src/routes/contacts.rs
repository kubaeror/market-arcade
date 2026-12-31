//! Task 8 contact routes: directory, trust/perk detail, inbox messages.

use std::collections::BTreeMap;

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use domain::content::contacts::ContactVoice;
use domain::enums::ContactId;
use engine::contacts::ContactDefinition;
use engine::progression::perks::EffectivePerk;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, verified_owner,
};
use crate::routes::pagination::{
    MAX_FILTER_QUERY_BYTES, QueryParamSource, paginate_query, parse_filter_query,
};
use crate::state::AppState;

/// Contacts sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/contacts", get(list_contacts))
        .route("/contacts/{id}", get(contact_detail))
        .route(
            "/contacts/{id}/messages/{message_id}/read",
            post(mark_message_read),
        )
}

#[derive(Debug, Clone, Serialize)]
pub struct ContactAvatarView {
    pub initials: String,
    pub color: String,
    pub accent: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrustThresholdView {
    pub level: u8,
    pub xp_required: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContactPerkView {
    pub level: u8,
    pub id: String,
    pub name: String,
    pub description: String,
    pub feature_tags: Vec<String>,
    pub params: BTreeMap<String, i64>,
    pub unlocked: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContactMessageView {
    pub id: u64,
    pub at_ms: i64,
    pub world_time_ms: i64,
    pub subject: String,
    pub body: String,
    pub read: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContactView {
    pub id: String,
    pub name: String,
    pub nickname: String,
    pub role: String,
    pub firm: String,
    pub bio: String,
    pub avatar: ContactAvatarView,
    pub services: Vec<String>,
    pub voice: Option<ContactVoice>,
    pub patron_of: Vec<String>,
    pub ally_of: Vec<String>,
    pub protected: bool,
    pub unlocked: bool,
    pub level: u8,
    pub xp: i64,
    pub next_level_xp: Option<i64>,
    pub trust_thresholds: Vec<TrustThresholdView>,
    pub perks: Vec<ContactPerkView>,
    pub active_features: Vec<String>,
    pub messages_count: usize,
    pub unread_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContactDetailView {
    #[serde(flatten)]
    pub contact: ContactView,
    pub messages: Vec<ContactMessageView>,
    pub effective_perks: Vec<EffectivePerk>,
}

#[allow(clippy::too_many_arguments)]
fn build_contact_view(
    state: &AppState,
    world: &engine::World,
    definition: &ContactDefinition,
    viewer: Option<&str>,
) -> ContactView {
    let contact_id = definition.id;
    let id_raw = contact_id.as_str();
    let public = state.content.contact(id_raw);
    let profile_state = viewer
        .and_then(|profile| world.profile(profile))
        .and_then(|profile| profile.contacts.get(&contact_id).copied());
    let unlocked = profile_state.is_some_and(|contact| contact.unlocked);
    let level = profile_state.map_or(0, |contact| contact.level);
    let xp = profile_state.map_or(0, |contact| contact.xp);
    let thresholds = (1..=5)
        .filter_map(|threshold_level| {
            let base = definition.base_threshold(threshold_level)?;
            let scaled = viewer
                .and_then(|profile| {
                    engine::progression::contacts::contact_trust_threshold(
                        world,
                        profile,
                        contact_id,
                        threshold_level,
                    )
                })
                .unwrap_or(base);
            Some(TrustThresholdView {
                level: threshold_level,
                xp_required: scaled,
            })
        })
        .collect::<Vec<_>>();
    let next_level_xp = if unlocked && level < 5 {
        thresholds
            .iter()
            .find(|row| row.level == level + 1)
            .map(|row| row.xp_required)
    } else {
        None
    };
    let perks = definition
        .perks
        .iter()
        .map(|perk| ContactPerkView {
            level: perk.level,
            id: perk.id.clone(),
            name: perk.name.clone(),
            description: perk.description.clone(),
            feature_tags: perk.feature_tags.clone(),
            params: perk.params.clone(),
            unlocked: unlocked && level >= perk.level,
        })
        .collect::<Vec<_>>();
    let mut active_features: Vec<String> = definition
        .perks
        .iter()
        .filter(|perk| unlocked && level >= perk.level)
        .flat_map(|perk| perk.feature_tags.clone())
        .collect();
    active_features.sort();
    active_features.dedup();
    let (messages_count, unread_count) = viewer
        .and_then(|profile| world.player_progression(profile))
        .map_or((0, 0), |progression| {
            let messages = progression
                .contact_messages
                .get(id_raw)
                .map_or(&[][..], |messages| messages.as_slice());
            (
                messages.len(),
                messages.iter().filter(|message| !message.read).count(),
            )
        });
    ContactView {
        id: id_raw.to_string(),
        name: definition.name.clone(),
        nickname: definition.nickname.clone(),
        role: definition.role.clone(),
        firm: public.map_or_else(String::new, |contact| contact.firm.clone()),
        bio: public.map_or_else(String::new, |contact| contact.bio.clone()),
        avatar: ContactAvatarView {
            initials: definition.initials.clone(),
            color: definition.color.clone(),
            accent: definition.accent.clone(),
        },
        services: public.map_or_else(Vec::new, |contact| contact.services.clone()),
        voice: public.and_then(|contact| contact.voice.clone()),
        patron_of: public.map_or_else(Vec::new, |contact| contact.patron_of.clone()),
        ally_of: public.map_or_else(Vec::new, |contact| contact.ally_of.clone()),
        protected: true,
        unlocked,
        level,
        xp,
        next_level_xp,
        trust_thresholds: thresholds,
        perks,
        active_features,
        messages_count,
        unread_count,
    }
}

#[derive(Debug, Deserialize)]
struct ContactsQuery {
    #[serde(default)]
    unlocked: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    service: Option<String>,
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    per_page: Option<String>,
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for ContactsQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "unlocked" => self.unlocked.as_deref(),
            "path" => self.path.as_deref(),
            "service" => self.service.as_deref(),
            "limit" => self.limit.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "page" => self.page.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

async fn list_contacts(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<ContactsQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let only_unlocked = crate::routes::market::query_bool(&query, "unlocked")?;
    let path_filter = parse_filter_query(&query, "path", MAX_FILTER_QUERY_BYTES)?
        .map(|value| value.to_lowercase());
    let service_filter = parse_filter_query(&query, "service", MAX_FILTER_QUERY_BYTES)?
        .map(|value| value.to_lowercase());
    let mut items = Vec::new();
    for contact_id in ContactId::ALL {
        let Some(definition) = world.contacts.get(&contact_id) else {
            continue;
        };
        let view = build_contact_view(&state, &world, definition, viewer.as_deref());
        if only_unlocked && !view.unlocked {
            continue;
        }
        if let Some(path) = path_filter.as_deref()
            && !view.patron_of.iter().any(|value| value == path)
            && !view.ally_of.iter().any(|value| value == path)
        {
            continue;
        }
        if let Some(service) = service_filter.as_deref()
            && !view.services.iter().any(|value| value == service)
        {
            continue;
        }
        items.push(view);
    }
    let page = paginate_query(items, &query, 50, 200)?;
    Ok(Json(json!({
        "items": page.items,
        "total": page.total,
        "limit": page.limit,
        "next_cursor": page.next_cursor,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

fn parse_contact_id(raw: &str) -> Result<ContactId, ApiError> {
    ContactId::parse(raw).map_err(|_| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "contact_not_found",
            format!("Unknown contact `{raw}`"),
        )
    })
}

async fn contact_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<ContactDetailView>, ApiError> {
    let contact_id = parse_contact_id(&id)?;
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let definition = world
        .contacts
        .get(&contact_id)
        .ok_or_else(ApiError::not_found)?;
    let contact = build_contact_view(&state, &world, definition, viewer.as_deref());
    let messages = viewer
        .as_deref()
        .and_then(|profile| world.player_progression(profile))
        .and_then(|progression| {
            progression
                .contact_messages
                .get(contact_id.as_str())
                .cloned()
        })
        .unwrap_or_default()
        .into_iter()
        .map(|message| ContactMessageView {
            id: message.id,
            at_ms: message.at_ms,
            world_time_ms: message.world_time_ms,
            subject: message.subject,
            body: message.body,
            read: message.read,
        })
        .collect();
    let effective_perks = viewer
        .as_deref()
        .map(|profile| engine::progression::perks::effective_perks(&world, profile))
        .unwrap_or_default()
        .into_iter()
        .filter(|perk| perk.contact == contact_id.as_str())
        .collect();
    Ok(Json(ContactDetailView {
        contact,
        messages,
        effective_perks,
    }))
}

async fn mark_message_read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, raw_message_id)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let contact_id = parse_contact_id(&id)?;
    let message_id = raw_message_id.trim().parse::<u64>().map_err(|_| {
        ApiError::bad_request(
            "invalid_request",
            format!("message id must be a non-negative integer, got `{raw_message_id}`"),
        )
    })?;
    let claims = mutation_claims(&state, &headers)?;
    let noop = {
        let world = state.world.lock().await;
        let owner = verified_owner(&world, &claims)?;
        if engine::progression::contacts::contact_message_exists(
            &world, &owner, contact_id, message_id,
        )
        .map_err(ApiError::from)?
        {
            None
        } else {
            let definition = world
                .contacts
                .get(&contact_id)
                .cloned()
                .ok_or_else(ApiError::not_found)?;
            let contact = build_contact_view(&state, &world, &definition, Some(&owner));
            Some((contact, world.revision, world.world_time_ms))
        }
    };
    if let Some((contact, revision, world_time_ms)) = noop {
        return Ok(Json(json!({
            "revision": revision,
            "world_time_ms": world_time_ms,
            "contact_id": contact_id.as_str(),
            "message_id": message_id,
            "marked": false,
            "contact": contact,
        })));
    }
    let ((marked, contact), revision, world_time_ms) = state
        .commit_mutation_if(|world| {
            let owner = verified_owner(world, &claims)?;
            let marked = engine::progression::contacts::mark_contact_message_read(
                world, &owner, contact_id, message_id,
            )
            .map_err(ApiError::from)?;
            let definition = world
                .contacts
                .get(&contact_id)
                .cloned()
                .ok_or_else(ApiError::not_found)?;
            let contact = build_contact_view(&state, world, &definition, Some(&owner));
            if marked {
                world.revision = world.revision.saturating_add(1);
            }
            Ok(((marked, contact), marked))
        })
        .await?;
    if marked {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "contact_message_read");
    }
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "contact_id": contact_id.as_str(),
        "message_id": message_id,
        "marked": marked,
        "contact": contact,
    })))
}
