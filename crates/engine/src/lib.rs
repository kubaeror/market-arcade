//! VAULT730 deterministic game engine.
//!
//! The engine owns the world: state, clock, economy rules, market matching,
//! VAULT730 storefront, inventory, bots, events and progression. It is a pure
//! crate — no HTTP, no database, no external I/O — so the whole simulation is
//! reproducible from `(seed, commands)`.
//!
//! Every state change goes through a pure engine operation that returns a
//! structured result; the server never mutates state directly. The snapshot
//! carries profiles, the single active session, virtual clock and offline
//! catch-up, contact catalogue, append-only ledger, operator codes and
//! subsystem states (with serde defaults for older snapshots).

pub mod auto_buy;
pub mod catalog_index;
pub mod chunked_vec;
pub mod codes;
pub mod contacts;
pub mod cow;
pub(crate) mod transient_cache;
pub use cow::CowSlotIdentity;
pub mod credit;
pub mod economy;
pub mod error;
pub mod event_log;
pub mod exchange;
pub mod games;
pub mod idempotency;
pub mod instruments;
pub mod invariants;
pub mod inventory;
pub mod items;
pub mod ledger;
pub mod lots;
pub mod market;
pub mod market_events;
pub mod mib;
pub mod office;
pub mod predictions;
pub mod profile;
pub mod profile_preferences;
pub mod progression;
pub mod quiet;
pub mod realism;
pub mod scenario;
pub mod sim;
pub mod snapshot;
pub mod subsystems;
pub mod tape;
mod tick_checkpoint;
pub mod trade_journal;
pub(crate) mod util;
pub mod valuation;
mod valuation_fvm;
pub mod vault;
pub mod venues;
pub mod venues_alloc;
pub mod wanted;
pub mod world;
pub mod world_events;

pub use codes::{Code, CodeRedeemOutcome, NewCode};
pub use error::{EngineErrorInfo, WorldError};
pub use inventory::{
    InventoryState, ItemInstance, ItemStack, StackLot, StackMintSpec, SupplyLedger,
    SupplyOwnerBucket,
};
pub use ledger::{LedgerEntry, LedgerKind};
pub use profile::{Avatar, Balances, Profile, compute_net_worth_basic};
pub use world::{
    ActiveSession, CatchupRecord, CatchupSummary, SessionEnded, SessionStart, TickSummary, World,
    WorldRules, initialize_new_world,
};

#[cfg(test)]
pub(crate) mod test_support {
    use std::collections::BTreeMap;

    use domain::catalog::{Catalog, parse_catalog};
    use domain::content::{CONTENT_FILES, ContentBundle, parse_content};

    /// Loads the committed curated fixture once through a single path helper so
    /// unit tests do not duplicate fixture-layout assumptions.
    pub(crate) fn load_curated_catalog_and_content() -> (Catalog, ContentBundle) {
        let data_dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
        let catalog_text = std::fs::read_to_string(data_dir.join("catalog.json"))
            .expect("read curated catalog fixture");
        let catalog = parse_catalog(&catalog_text).expect("curated catalog parses");
        let documents = CONTENT_FILES
            .into_iter()
            .map(|stem| {
                let path = data_dir.join("content").join(format!("{stem}.json"));
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
                (stem.to_string(), text)
            })
            .collect::<BTreeMap<_, _>>();
        let content = parse_content(&documents).expect("curated content parses");
        (catalog, content)
    }
}
