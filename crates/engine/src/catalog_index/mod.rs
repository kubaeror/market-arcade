//! Compact catalog metadata index derived from the loaded catalog at runtime
//! (rebuilt on snapshot hydration, not persisted).
//!
//! The engine is pure and does not read files, so the world carries the
//! subset of catalog metadata the economy rules need: category/rarity/
//! collection references, container drop tables, base collections and
//! variant float ranges. Display copy and image filenames stay in the server's
//! full [`domain::catalog::Catalog`].

mod lookup;
mod state;
#[cfg(test)]
mod tests;
mod views;

pub(crate) use state::record_catalog_fallback_scan;
// Preserved crate-visible paths from the pre-split module.
#[allow(unused_imports)]
pub(crate) use state::{BaseClassFlags, TradableFlagsCache};
pub use state::{
    BaseMeta, CatalogIndex, ContainerMeta, DropRow, SkuMeta, catalog_fallback_scan_count,
    reset_catalog_fallback_scan_count,
};
