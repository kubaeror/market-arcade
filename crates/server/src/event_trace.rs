//! Operator event/command trace views and text rendering (Task T51).
//!
//! All views expose sanitized structured metadata, resolved profile/firm and
//! catalog display names and formatted USD values. Raw world patches/deltas,
//! session material, cookies and operator/session secrets are never included.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::http::StatusCode;
use domain::Wallet;
use domain::catalog::Catalog;
use domain::format_usd_cents;
use engine::catalog_index::CatalogIndex;
use engine::event_log::{
    AccountDelta, CommandLogEntry, EventLogError, EventLogProjection, ReplayLog, world_fingerprint,
};
use engine::ledger::LedgerKind;
use engine::world::World;
use serde::Serialize;

use crate::error::ApiError;
use crate::routes::pagination::{
    MAX_FILTER_QUERY_BYTES, QueryParamSource, paginate_query, parse_filter_query,
};

/// One resolved account cash delta row in a trace view.
#[derive(Debug, Clone, Serialize)]
pub struct TraceAccountDeltaView {
    /// Profile/account id.
    pub profile_id: String,
    /// Resolved profile/firm display name when known.
    pub profile_name: Option<String>,
    /// Wallet key (`market`/`vault`).
    pub wallet: String,
    /// Ledger movement kind key.
    pub kind: String,
    /// Signed integer-cent amount.
    pub amount_cents: i64,
    /// Formatted USD amount.
    pub amount_usd: String,
    /// Balance after the movement in integer cents.
    pub balance_after_cents: i64,
    /// Formatted USD balance after.
    pub balance_after_usd: String,
}

/// One sanitized structured trace entry view.
#[derive(Debug, Clone, Serialize)]
pub struct TraceEntryView {
    /// Monotonic log sequence.
    pub seq: u64,
    /// World revision after the command.
    pub revision: u64,
    /// Ticks processed after the command.
    pub tick: u64,
    /// Virtual world time in milliseconds.
    pub world_time_ms: i64,
    /// Sanitized command name.
    pub command: String,
    /// Optional agent/firm id.
    pub agent_id: Option<String>,
    /// Resolved agent/firm display name.
    pub agent_name: Option<String>,
    /// Optional account/profile id.
    pub account_id: Option<String>,
    /// Resolved account/profile display name.
    pub account_name: Option<String>,
    /// Optional venue key.
    pub venue: Option<String>,
    /// Optional signed integer-cent amount.
    pub amount_cents: Option<i64>,
    /// Formatted USD amount.
    pub amount_usd: Option<String>,
    /// Sanitized reference map.
    pub refs: BTreeMap<String, String>,
    /// Resolved profile/catalog display names for references.
    pub resolved_refs: BTreeMap<String, String>,
    /// Resolved account cash deltas.
    pub account_deltas: Vec<TraceAccountDeltaView>,
    /// Entry fingerprint as 16-digit hex.
    pub fingerprint: String,
}

/// Read-only reconstruction summary at the requested revision/tick.
#[derive(Debug, Clone, Serialize)]
pub struct TraceReconstructionView {
    /// Requested exact revision, when supplied.
    pub requested_revision: Option<u64>,
    /// Requested tick, when supplied.
    pub requested_tick: Option<u64>,
    /// Reconstructed revision.
    pub revision: u64,
    /// Reconstructed ticks processed.
    pub tick: u64,
    /// Reconstructed virtual world time.
    pub world_time_ms: i64,
    /// Reconstructed deterministic state fingerprint (16-digit hex).
    pub state_fingerprint: String,
    /// Whether the reconstructed state exactly matches the live world.
    pub matches_live_world: bool,
    /// Number of retained entries replayed.
    pub entries_replayed: usize,
}

/// `GET /api/operator/economy/trace` response.
#[derive(Debug, Clone, Serialize)]
pub struct OperatorTraceResponse {
    /// Live world revision.
    pub revision: u64,
    /// Live world time in milliseconds.
    pub world_time_ms: i64,
    /// Server wall-clock timestamp in milliseconds.
    pub server_time_ms: i64,
    /// Auth class marker.
    pub auth_class: &'static str,
    /// Redaction contract marker.
    pub redaction: &'static str,
    /// Total matching entries before pagination.
    pub total: usize,
    /// Effective page limit.
    pub limit: usize,
    /// Opaque next-page cursor when more entries match.
    pub next_cursor: Option<String>,
    /// Whether more entries match.
    pub has_more: bool,
    /// Incremental aggregate projection over the retained log.
    pub projection: EventLogProjection,
    /// Reconstructed state summary.
    pub reconstruction: TraceReconstructionView,
    /// Sanitized trace entries, newest first.
    pub items: Vec<TraceEntryView>,
}

fn ledger_kind_key(kind: LedgerKind) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| "other".to_string())
}

fn wallet_key(wallet: Wallet) -> String {
    serde_json::to_value(wallet)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| "market".to_string())
}

/// Resolves a profile or autonomous-agent/firm display name.
#[must_use]
pub fn resolve_actor_name(world: &World, id: &str) -> Option<String> {
    if let Some(profile) = world.profile(id) {
        let name = profile.name.trim();
        if !name.is_empty() {
            return Some(name.to_string());
        }
    }
    for bot in world.bots.bots.values() {
        if (bot.actor_id == id || bot.id == id) && !bot.name.trim().is_empty() {
            return Some(bot.name.clone());
        }
    }
    None
}

fn resolve_ref_value(world: &World, key: &str, value: &str) -> Option<String> {
    let lower = key.to_ascii_lowercase();
    if lower.contains("sku")
        || lower.contains("item")
        || lower.contains("base")
        || lower.contains("container")
    {
        return world.catalog.display_name_for_sku(value);
    }
    if lower.contains("profile") || lower == "account_id" || lower == "agent_id" {
        return resolve_actor_name(world, value);
    }
    None
}

fn account_delta_view(world: &World, delta: &AccountDelta) -> TraceAccountDeltaView {
    TraceAccountDeltaView {
        profile_id: delta.profile_id.clone(),
        profile_name: resolve_actor_name(world, &delta.profile_id),
        wallet: wallet_key(delta.wallet),
        kind: ledger_kind_key(delta.kind),
        amount_cents: delta.amount_cents,
        amount_usd: format_usd_cents(delta.amount_cents),
        balance_after_cents: delta.balance_after_cents,
        balance_after_usd: format_usd_cents(delta.balance_after_cents),
    }
}

/// Converts one sanitized log entry into an operator trace view.
#[must_use]
pub fn trace_entry_view(world: &World, entry: &CommandLogEntry) -> TraceEntryView {
    let mut resolved_refs = BTreeMap::new();
    for (key, value) in &entry.refs {
        if let Some(resolved) = resolve_ref_value(world, key, value) {
            resolved_refs.insert(key.clone(), resolved);
        }
    }
    let account_name = entry
        .account_id
        .as_deref()
        .and_then(|id| resolve_actor_name(world, id));
    let agent_name = entry
        .agent_id
        .as_deref()
        .and_then(|id| resolve_actor_name(world, id));
    TraceEntryView {
        seq: entry.seq,
        revision: entry.revision,
        tick: entry.tick,
        world_time_ms: entry.world_time_ms,
        command: entry.command.clone(),
        agent_id: entry.agent_id.clone(),
        agent_name,
        account_id: entry.account_id.clone(),
        account_name,
        venue: entry.venue.clone(),
        amount_cents: entry.amount_cents,
        amount_usd: entry.amount_cents.map(format_usd_cents),
        refs: entry.refs.clone(),
        resolved_refs,
        account_deltas: entry
            .account_deltas
            .iter()
            .map(|delta| account_delta_view(world, delta))
            .collect(),
        fingerprint: format!("{:016x}", entry.fingerprint),
    }
}

fn parse_u64_query<Q: QueryParamSource + ?Sized>(
    query: &Q,
    key: &str,
) -> Result<Option<u64>, ApiError> {
    let Some(raw) = parse_filter_query(query, key, 32)? else {
        return Ok(None);
    };
    raw.parse::<u64>()
        .map(Some)
        .map_err(|_| ApiError::bad_request("invalid_request", format!("invalid `{key}`")))
}

fn trace_error(err: EventLogError) -> ApiError {
    match err {
        EventLogError::RevisionUnavailable { revision } => ApiError::new(
            StatusCode::NOT_FOUND,
            "trace_revision_unavailable",
            format!("Event log cannot reconstruct revision {revision}"),
        ),
        EventLogError::TickUnavailable { tick } => ApiError::new(
            StatusCode::NOT_FOUND,
            "trace_tick_unavailable",
            format!("Event log cannot reconstruct tick {tick}"),
        ),
        other => ApiError::bad_request("invalid_event_log", other.to_string()),
    }
}

/// Builds the operator trace response from the live world, log and query.
///
/// # Errors
///
/// Returns structured validation, unavailable revision/tick or invalid event
/// log errors.
#[allow(clippy::too_many_lines)]
pub fn build_operator_trace<Q: QueryParamSource + ?Sized>(
    world: &World,
    log: &ReplayLog,
    query: &Q,
    server_time_ms: i64,
) -> Result<OperatorTraceResponse, ApiError> {
    let requested_revision = parse_u64_query(query, "revision")?;
    let requested_tick = parse_u64_query(query, "tick")?;
    if requested_revision.is_some() && requested_tick.is_some() {
        return Err(ApiError::bad_request(
            "invalid_request",
            "specify either `revision` or `tick`, not both",
        ));
    }
    let outcome = if let Some(revision) = requested_revision {
        log.replay_to_revision(revision).map_err(trace_error)?
    } else if let Some(tick) = requested_tick {
        log.replay_to_tick(tick).map_err(trace_error)?
    } else {
        log.replay().map_err(trace_error)?
    };
    let live_fingerprint = world_fingerprint(world)
        .map_err(|err| ApiError::internal(format!("live world fingerprint failed: {err}")))?;
    let matches_live_world =
        outcome.state_fingerprint == live_fingerprint && outcome.revision == world.revision;
    let command_filter = parse_filter_query(query, "command", MAX_FILTER_QUERY_BYTES)?
        .map(|value| value.to_ascii_lowercase());
    let venue_filter =
        parse_filter_query(query, "venue", 32)?.map(|value| value.to_ascii_lowercase());
    let profile_filter = parse_filter_query(query, "profile_id", 64)?;
    let mut items: Vec<TraceEntryView> = log
        .entries()
        .iter()
        .filter(|entry| {
            command_filter
                .as_deref()
                .is_none_or(|filter| entry.command.to_ascii_lowercase() == filter)
        })
        .filter(|entry| {
            venue_filter.as_deref().is_none_or(|filter| {
                entry
                    .venue
                    .as_deref()
                    .is_some_and(|venue| venue.eq_ignore_ascii_case(filter))
            })
        })
        .filter(|entry| {
            profile_filter.as_deref().is_none_or(|filter| {
                entry.account_id.as_deref() == Some(filter)
                    || entry.refs.values().any(|value| value == filter)
                    || entry
                        .account_deltas
                        .iter()
                        .any(|delta| delta.profile_id == filter)
            })
        })
        .map(|entry| trace_entry_view(world, entry))
        .collect();
    items.reverse();
    let page = paginate_query(items, query, 50, 200)?;
    let has_more = page.next_cursor.is_some();
    Ok(OperatorTraceResponse {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        server_time_ms,
        auth_class: "operator_bearer",
        redaction: "aggregate_trace_no_secrets",
        total: page.total,
        limit: page.limit,
        next_cursor: page.next_cursor,
        has_more,
        projection: log.projection().clone(),
        reconstruction: TraceReconstructionView {
            requested_revision,
            requested_tick,
            revision: outcome.revision,
            tick: outcome.tick,
            world_time_ms: outcome.world.world_time_ms,
            state_fingerprint: format!("{:016x}", outcome.state_fingerprint),
            matches_live_world,
            entries_replayed: outcome.entries_replayed,
        },
        items: page.items,
    })
}

/// Renders a deterministic human-readable trace report for CLI debugging.
#[must_use]
pub fn render_trace_text(response: &OperatorTraceResponse) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let reconstruction = &response.reconstruction;
    let _ = writeln!(
        out,
        "event trace: log_rev={} tick={} world_time_ms={} fingerprint={} matches_live={} entries_replayed={}",
        reconstruction.revision,
        reconstruction.tick,
        reconstruction.world_time_ms,
        reconstruction.state_fingerprint,
        reconstruction.matches_live_world,
        reconstruction.entries_replayed
    );
    let _ = writeln!(
        out,
        "projection: entries={} commands={} venues={} amount={} account_deltas={}",
        response.projection.entry_count,
        response.projection.by_command.len(),
        response.projection.by_venue.len(),
        format_usd_cents(response.projection.total_amount_cents),
        response.projection.account_delta_count
    );
    for item in &response.items {
        let amount = item.amount_usd.as_deref().unwrap_or("$0.00");
        let account = item.account_name.as_deref().map_or_else(
            || item.account_id.clone().unwrap_or_default(),
            str::to_string,
        );
        let agent = item
            .agent_name
            .as_deref()
            .map_or_else(|| item.agent_id.clone().unwrap_or_default(), str::to_string);
        let _ = writeln!(
            out,
            "#{} rev={} tick={} wt={} command={} agent={} account={} venue={} amount={} fingerprint={}",
            item.seq,
            item.revision,
            item.tick,
            item.world_time_ms,
            item.command,
            agent,
            account,
            item.venue.as_deref().unwrap_or("-"),
            amount,
            item.fingerprint
        );
        for (key, value) in &item.refs {
            let resolved = item
                .resolved_refs
                .get(key)
                .map_or_else(String::new, |name| format!(" ({name})"));
            let _ = writeln!(out, "  ref {key}={value}{resolved}");
        }
        for delta in &item.account_deltas {
            let name = delta
                .profile_name
                .as_deref()
                .map_or_else(String::new, |name| format!(" ({name})"));
            let _ = writeln!(
                out,
                "  account {}{} {} {} {} balance {}",
                delta.profile_id,
                name,
                delta.wallet,
                delta.kind,
                delta.amount_usd,
                delta.balance_after_usd
            );
        }
    }
    out
}

/// Builds a trace response directly from an offline replay log for the CLI.
///
/// # Errors
///
/// Returns structured event log/replay errors.
pub fn build_offline_trace(
    log: &ReplayLog,
    target_revision: Option<u64>,
    target_tick: Option<u64>,
    catalog: Option<&Catalog>,
) -> Result<OperatorTraceResponse, EventLogError> {
    let mut outcome = if let Some(revision) = target_revision {
        log.replay_to_revision(revision)?
    } else if let Some(tick) = target_tick {
        log.replay_to_tick(tick)?
    } else {
        log.replay()?
    };
    if let Some(catalog) = catalog {
        outcome.world.catalog = Arc::new(CatalogIndex::from_catalog(catalog));
    }
    let world = &outcome.world;
    let items: Vec<TraceEntryView> = log
        .entries()
        .iter()
        .rev()
        .map(|entry| trace_entry_view(world, entry))
        .collect();
    Ok(OperatorTraceResponse {
        revision: outcome.revision,
        world_time_ms: outcome.world.world_time_ms,
        server_time_ms: 0,
        auth_class: "offline_cli",
        redaction: "aggregate_trace_no_secrets",
        total: items.len(),
        limit: items.len(),
        next_cursor: None,
        has_more: false,
        projection: log.projection().clone(),
        reconstruction: TraceReconstructionView {
            requested_revision: target_revision,
            requested_tick: target_tick,
            revision: outcome.revision,
            tick: outcome.tick,
            world_time_ms: outcome.world.world_time_ms,
            state_fingerprint: format!("{:016x}", outcome.state_fingerprint),
            matches_live_world: false,
            entries_replayed: outcome.entries_replayed,
        },
        items,
    })
}
