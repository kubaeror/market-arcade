#![allow(dead_code)]
//! Shared test helpers that read committed data files and call the pure
//! domain parsers (tests are allowed to perform file I/O; domain/engine are not).

use std::collections::BTreeMap;
use std::path::Path;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::{CONTENT_FILES, ContentBundle, parse_content};

pub mod games_artifact;

/// Reads `catalog.json` and `content/*.json` beneath `data_dir` and parses them
/// through the domain schema parsers.
pub fn load_catalog_and_content(data_dir: &Path) -> (Catalog, ContentBundle) {
    let catalog_path = data_dir.join("catalog.json");
    let catalog_text = std::fs::read_to_string(&catalog_path)
        .unwrap_or_else(|err| panic!("read {}: {err}", catalog_path.display()));
    let catalog = parse_catalog(&catalog_text).expect("catalog parses");
    let content_dir = data_dir.join("content");
    let documents = CONTENT_FILES
        .into_iter()
        .map(|stem| {
            let path = content_dir.join(format!("{stem}.json"));
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
            (stem.to_string(), text)
        })
        .collect::<BTreeMap<_, _>>();
    let content = parse_content(&documents).expect("content parses");
    (catalog, content)
}

/// Repository production `data/` directory (full committed catalog).
pub fn repository_data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

/// Small committed curated catalog fixture used by legacy behavioral tests
/// that depend on curated SKU IDs, prices and fast world initialization.
pub fn curated_data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated")
}

/// Builds a fresh world from the curated test fixture at `now_ms`.
pub fn market_world(now_ms: i64) -> (engine::world::World, Catalog) {
    let data_dir = curated_data_dir();
    let (catalog, content) = load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    let world = engine::world::initialize_new_world(&catalog, &content, &config, 730, now_ms)
        .expect("world initializes");
    (world, catalog)
}
