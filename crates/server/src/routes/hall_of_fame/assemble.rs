use crate::catalog_index::CatalogIndex;
use crate::dto::hall_of_fame::HallOfFameResponse;

use super::snapshots::{HallSnapshot, craft_entry, float_entry};

pub(super) fn assemble_response(
    index: &CatalogIndex,
    snapshot: HallSnapshot,
) -> HallOfFameResponse {
    let float_museum = snapshot
        .float_museum
        .into_iter()
        .enumerate()
        .filter_map(|(position, entry)| float_entry(index, position + 1, entry))
        .collect();
    let top_crafts = snapshot
        .top_crafts
        .into_iter()
        .enumerate()
        .filter_map(|(position, entry)| craft_entry(index, position + 1, entry))
        .collect();
    HallOfFameResponse {
        float_museum,
        top_crafts,
        top_collectors: snapshot.top_collectors,
        stats: snapshot.stats,
        viewer: snapshot.viewer,
        revision: snapshot.revision,
        world_time_ms: snapshot.world_time_ms,
    }
}
