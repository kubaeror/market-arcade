//! Market order-book streaming DTOs.

use serde::Serialize;

/// Public streaming capability/cap summary.
#[derive(Debug, Clone, Serialize)]
pub struct MarketStreamConfigView {
    /// Maximum queue events.
    pub max_queue_events: u32,
    /// Event TTL in ticks.
    pub event_ttl_ticks: u32,
    /// Maximum events per tick.
    pub max_events_per_tick: u32,
    /// Heartbeat interval ticks.
    pub heartbeat_ticks: u32,
}
