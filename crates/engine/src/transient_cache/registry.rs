use std::fmt;
use std::sync::{Arc, Mutex};

use super::market::{DerivedFastCache, DerivedHistoryCache, DerivedMarketCache, RegimeTapeCache};
use super::valuation::{ContainerFloorCache, EventShockCache, SkuFvmCache};
use crate::valuation::dynamics::DerivedNoiseCache;

#[derive(Default)]
pub(crate) struct TransientCaches {
    pub(super) derived_markets: Mutex<DerivedMarketCache>,
    pub(super) derived_fast: Mutex<DerivedFastCache>,
    pub(super) sku_fvm: Mutex<SkuFvmCache>,
    pub(super) container_floors: Mutex<ContainerFloorCache>,
    pub(crate) container_ev_models: Mutex<crate::items::containers::ContainerEvModelCache>,
    pub(super) derived_history: Mutex<DerivedHistoryCache>,
    pub(super) derived_noise_origins: Mutex<DerivedNoiseCache>,
    pub(crate) npc_tape: Mutex<crate::world_events::rivals::npc::RivalryTapeCache>,
    pub(super) regime_tape: Mutex<RegimeTapeCache>,
    /// Cached active-event target shock sum keyed by `(world_time_ms,
    /// world_events lineage, world_events generation)`.
    pub(crate) event_shock: Mutex<EventShockCache>,
    /// Cached tradable/category SKU focus pool keyed by the catalog `Arc`
    /// identity so hydration/catalog replacement recomputes it.
    pub(crate) focus_pool: Mutex<
        Option<(
            Arc<crate::catalog_index::CatalogIndex>,
            Arc<crate::sim::bots::BotFocusPool>,
        )>,
    >,
    /// Cached deterministic Quiet indication stackable SKU pool keyed by the
    /// catalog `Arc` identity (replacement invalidates; clone resets).
    pub(super) quiet_stackables: QuietStackablesCache,
}

pub(super) type QuietStackablesCache =
    Mutex<Option<(Arc<crate::catalog_index::CatalogIndex>, Arc<Vec<String>>)>>;

impl Clone for TransientCaches {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for TransientCaches {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for TransientCaches {}

impl fmt::Debug for TransientCaches {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("TransientCaches")
    }
}
