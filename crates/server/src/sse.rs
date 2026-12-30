//! Server-Sent Events at `GET /api/events`.
//!
//! Every SSE frame carries an event id of the form `<boot-epoch>-<seq>`, where
//! the epoch uniquely identifies the API process/boot and `<seq>` is a
//! process-local monotonic sequence. Publishable events are retained in a
//! bounded in-memory ring so reconnecting clients can resume with
//! `Last-Event-ID` within the same epoch. When the requested id is malformed,
//! from another epoch (e.g. a previous process), evicted or from the future, or
//! a slow client lags the broadcast channel, the stream emits an explicit named
//! `resync_required` event (JSON `type: "resync_required"`) with the current
//! revision/status so the client invalidates all cached data instead of
//! silently missing updates.
//!
//! Observability: the hub tracks `connections_total`, `resyncs_total`,
//! `replayed_events_total` and `subscriber_count`, exposed through
//! `GET /api/metrics`; `AppState::broadcast` also counts emitted broadcasts.
//! Hardening subscriber permits are held for the stream lifetime, so the
//! subscriber cap and replay ring are independent knobs.
//!
//! The pure hub core lives in [`crate::runtime::sse`]; this server module
//! re-exports its public API and hosts the Axum handler, stream and tests.

#[cfg(test)]
pub(crate) use crate::runtime::sse::parse_replay_events;
pub use crate::runtime::sse::{
    DEFAULT_SSE_REPLAY_EVENTS, EventId, MAX_SSE_REPLAY_EVENTS, SseHub, StampedEvent,
    SubscriptionPlan, parse_event_id, replay_events_from_env,
};

mod handler;
mod stream;
#[cfg(test)]
mod tests;

pub use handler::events;
