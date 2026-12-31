//! Transport-neutral SSE hub core: epoch-qualified event ids, bounded replay
//! ring, broadcast fan-out and replay/resync planning.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use tokio::sync::broadcast;

/// Default number of broadcast events retained for `Last-Event-ID` replay.
pub const DEFAULT_SSE_REPLAY_EVENTS: usize = 256;
/// Hard upper bound for the replay ring (and broadcast backlog sizing).
pub const MAX_SSE_REPLAY_EVENTS: usize = 4096;
const MIN_BROADCAST_CAPACITY: usize = 256;
const MAX_BROADCAST_CAPACITY: usize = 8192;

/// Parsed SSE resume key: `<epoch>-<seq>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventId {
    /// Boot/process epoch identifying the sequence space.
    pub epoch: String,
    /// Monotonic sequence within the epoch (0 = initial snapshot boundary).
    pub seq: u64,
}

/// Parses an event id of the form `<hex-epoch>-<decimal-seq>`.
#[must_use]
pub fn parse_event_id(raw: &str) -> Option<EventId> {
    let trimmed = raw.trim();
    let (epoch, seq) = trimmed.split_once('-')?;
    if epoch.is_empty()
        || seq.is_empty()
        || !epoch.bytes().all(|byte| byte.is_ascii_hexdigit())
        || !seq.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let seq = seq.parse::<u64>().ok()?;
    Some(EventId {
        epoch: epoch.to_string(),
        seq,
    })
}

/// One published SSE event stamped with a monotonic sequence id.
#[derive(Debug, Clone)]
pub struct StampedEvent {
    /// Full `<epoch>-<seq>` event id sent in the SSE `id:` field.
    pub id: String,
    /// Monotonic sequence within the hub epoch (starts at 1 for published events).
    pub seq: u64,
    /// Public JSON payload.
    pub payload: Value,
}

struct HubInner {
    next_seq: u64,
    ring: VecDeque<StampedEvent>,
    sender: broadcast::Sender<StampedEvent>,
}

/// Bounded replay ring + broadcast fan-out for SSE events.
///
/// Event ids include a per-process boot epoch (`<epoch>-<seq>`) so a stale
/// `Last-Event-ID` from a previous API process can never alias a sequence in
/// the new process even if the new process has already published more events
/// than the old sequence number. Within one epoch, sequence 0 is the initial
/// snapshot boundary and published events start at 1.
pub struct SseHub {
    epoch: String,
    replay_capacity: usize,
    inner: Mutex<HubInner>,
    connections_total: AtomicU64,
    resyncs_total: AtomicU64,
    replayed_events_total: AtomicU64,
    coalesced_events_total: AtomicU64,
}

/// What the hub should send immediately for a new SSE connection.
pub enum SubscriptionPlan {
    /// No `Last-Event-ID` header: send an initial revision snapshot.
    Initial {
        receiver: broadcast::Receiver<StampedEvent>,
        latest_seq: u64,
    },
    /// Valid id in this epoch with all subsequently published events retained.
    Replay {
        receiver: broadcast::Receiver<StampedEvent>,
        latest_seq: u64,
        events: Vec<StampedEvent>,
    },
    /// Id cannot be resumed: send an explicit `resync_required` event.
    Resync {
        receiver: broadcast::Receiver<StampedEvent>,
        latest_seq: u64,
        reason: &'static str,
    },
}

fn generate_epoch() -> String {
    static EPOCH_COUNTER: AtomicU64 = AtomicU64::new(1);
    let counter = EPOCH_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| u64::try_from(duration.as_nanos() & u128::from(u64::MAX)).ok())
        .unwrap_or(0);
    let pid = u64::from(std::process::id());
    let seed = nanos ^ pid.wrapping_shl(32) ^ counter.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    format!("{seed:016x}", seed = domain::rng::splitmix64(seed))
}

impl SseHub {
    /// Creates a hub with a fresh boot epoch and bounded replay ring (clamped
    /// to [`MAX_SSE_REPLAY_EVENTS`]).
    #[must_use]
    pub fn new(replay_capacity: usize) -> Self {
        Self::with_epoch(replay_capacity, generate_epoch())
    }

    /// Creates a hub with an explicit epoch (tests/tools).
    #[must_use]
    pub fn with_epoch(replay_capacity: usize, epoch: String) -> Self {
        let replay_capacity = replay_capacity.min(MAX_SSE_REPLAY_EVENTS);
        let broadcast_capacity = replay_capacity
            .saturating_mul(2)
            .clamp(MIN_BROADCAST_CAPACITY, MAX_BROADCAST_CAPACITY);
        let (sender, _) = broadcast::channel(broadcast_capacity);
        Self {
            epoch,
            replay_capacity,
            inner: Mutex::new(HubInner {
                next_seq: 0,
                ring: VecDeque::with_capacity(replay_capacity),
                sender,
            }),
            connections_total: AtomicU64::new(0),
            resyncs_total: AtomicU64::new(0),
            replayed_events_total: AtomicU64::new(0),
            coalesced_events_total: AtomicU64::new(0),
        }
    }

    /// Boot epoch embedded in every event id from this hub.
    #[must_use]
    pub fn epoch(&self) -> &str {
        &self.epoch
    }

    /// Formats the SSE event id for a sequence in this hub's epoch.
    #[must_use]
    pub fn event_id(&self, seq: u64) -> String {
        format!("{}-{seq}", self.epoch)
    }

    /// Configured replay ring capacity.
    #[must_use]
    pub fn replay_capacity(&self) -> usize {
        self.replay_capacity
    }

    /// Current number of retained replay events.
    #[must_use]
    pub fn ring_len(&self) -> usize {
        self.lock_inner().ring.len()
    }

    /// Latest assigned sequence (`0` before any event is published).
    #[must_use]
    pub fn latest_seq(&self) -> u64 {
        self.lock_inner().next_seq
    }

    /// Latest event id (`<epoch>-<latest_seq>`); `<epoch>-0` before any event.
    #[must_use]
    pub fn latest_event_id(&self) -> String {
        self.event_id(self.latest_seq())
    }

    /// Number of live broadcast receivers, i.e. active SSE stream subscribers
    /// (also includes short-lived receivers created while building a plan).
    ///
    /// `GET /api/metrics` reports this instead of the legacy raw
    /// `state.events.receiver_count()` channel.
    #[must_use]
    pub fn subscriber_count(&self) -> usize {
        self.lock_inner().sender.receiver_count()
    }

    /// Total SSE connections accepted by the `events` handler since process
    /// start.
    #[must_use]
    pub fn connections_total(&self) -> u64 {
        self.connections_total.load(Ordering::Relaxed)
    }

    /// Total `resync_required` events emitted (eviction/malformed/future/
    /// epoch mismatch/slow-client lag).
    #[must_use]
    pub fn resyncs_total(&self) -> u64 {
        self.resyncs_total.load(Ordering::Relaxed)
    }

    /// Total replayed events sent to reconnecting clients.
    #[must_use]
    pub fn replayed_events_total(&self) -> u64 {
        self.replayed_events_total.load(Ordering::Relaxed)
    }

    /// Records one accepted SSE connection (called from the `/api/events` handler).
    pub fn record_connection(&self) {
        self.connections_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records one emitted `resync_required` event.
    pub fn record_resync(&self) {
        self.resyncs_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records replayed events emitted to a reconnecting client.
    pub fn record_replayed_events(&self, count: usize) {
        if count > 0 {
            self.replayed_events_total
                .fetch_add(u64::try_from(count).unwrap_or(u64::MAX), Ordering::Relaxed);
        }
    }

    /// Records one buffered coalescible event dropped in favour of a newer one
    /// for a live subscriber (the final revision is always delivered).
    pub fn record_coalesced_event(&self) {
        self.coalesced_events_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Total buffered coalescible events merged for live subscribers.
    #[must_use]
    pub fn coalesced_events_total(&self) -> u64 {
        self.coalesced_events_total.load(Ordering::Relaxed)
    }

    fn lock_inner(&self) -> std::sync::MutexGuard<'_, HubInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Assigns the next monotonic sequence, stamps `<epoch>-<seq>`, appends to
    /// the bounded ring and broadcasts to live subscribers. Returns the event id.
    pub fn publish(&self, payload: Value) -> String {
        let mut inner = self.lock_inner();
        inner.next_seq = inner.next_seq.saturating_add(1);
        let seq = inner.next_seq;
        let event = StampedEvent {
            id: self.event_id(seq),
            seq,
            payload,
        };
        if self.replay_capacity > 0 {
            while inner.ring.len() >= self.replay_capacity {
                inner.ring.pop_front();
            }
            inner.ring.push_back(event.clone());
        }
        let _ = inner.sender.send(event.clone());
        event.id
    }

    /// Atomically subscribes to live events starting after the current latest
    /// sequence. Used after a subscriber lags to drop buffered history and
    /// resume from the resync boundary without a gap.
    #[must_use]
    pub fn subscribe_live(&self) -> (broadcast::Receiver<StampedEvent>, u64) {
        let inner = self.lock_inner();
        let receiver = inner.sender.subscribe();
        (receiver, inner.next_seq)
    }

    /// Atomically subscribes to live events and decides the replay/resync plan
    /// under the same lock so no event can fall between ring snapshot and
    /// live subscription.
    #[must_use]
    pub fn subscribe_plan(
        &self,
        last_event_id: Option<EventId>,
        malformed_last_event_id: bool,
    ) -> SubscriptionPlan {
        let inner = self.lock_inner();
        let receiver = inner.sender.subscribe();
        let latest_seq = inner.next_seq;
        if malformed_last_event_id {
            return SubscriptionPlan::Resync {
                receiver,
                latest_seq,
                reason: "malformed_last_event_id",
            };
        }
        let Some(last_event_id) = last_event_id else {
            return SubscriptionPlan::Initial {
                receiver,
                latest_seq,
            };
        };
        if last_event_id.epoch != self.epoch {
            return SubscriptionPlan::Resync {
                receiver,
                latest_seq,
                reason: "last_event_id_epoch_mismatch",
            };
        }
        if last_event_id.seq > latest_seq {
            return SubscriptionPlan::Resync {
                receiver,
                latest_seq,
                reason: "last_event_id_future",
            };
        }
        if last_event_id.seq == latest_seq {
            return SubscriptionPlan::Replay {
                receiver,
                latest_seq,
                events: Vec::new(),
            };
        }
        let needed_start = last_event_id.seq.saturating_add(1);
        let retained_from = inner.ring.front().map(|event| event.seq);
        match retained_from {
            Some(oldest) if oldest <= needed_start => {
                let events = inner
                    .ring
                    .iter()
                    .filter(|event| event.seq > last_event_id.seq)
                    .cloned()
                    .collect();
                SubscriptionPlan::Replay {
                    receiver,
                    latest_seq,
                    events,
                }
            }
            _ => SubscriptionPlan::Resync {
                receiver,
                latest_seq,
                reason: "last_event_id_evicted",
            },
        }
    }
}

/// Parses the replay-window env value, returning the default when unset/invalid.
#[must_use]
pub fn parse_replay_events(raw: Option<&str>) -> usize {
    let Some(raw) = raw else {
        return DEFAULT_SSE_REPLAY_EVENTS;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return DEFAULT_SSE_REPLAY_EVENTS;
    }
    match trimmed.parse::<usize>() {
        Ok(value) if value <= MAX_SSE_REPLAY_EVENTS => value,
        Ok(value) => {
            tracing::warn!(
                configured = value,
                max = MAX_SSE_REPLAY_EVENTS,
                "SSE_REPLAY_EVENTS exceeds maximum; clamping"
            );
            MAX_SSE_REPLAY_EVENTS
        }
        Err(_) => {
            tracing::warn!(
                value = %raw,
                default = DEFAULT_SSE_REPLAY_EVENTS,
                "invalid SSE_REPLAY_EVENTS; using default"
            );
            DEFAULT_SSE_REPLAY_EVENTS
        }
    }
}

/// Parses `SSE_REPLAY_EVENTS` from the environment (default 256, clamped to the
/// hub's hard maximum). Invalid values log a warning and use the default.
#[must_use]
pub fn replay_events_from_env() -> usize {
    parse_replay_events(std::env::var("SSE_REPLAY_EVENTS").ok().as_deref())
}
