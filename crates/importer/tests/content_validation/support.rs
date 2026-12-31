use std::path::{Path, PathBuf};

use importer::content::validate::{load_content, validate_bundle};
use importer::model::Catalog;
use importer::validate::load_catalog;

pub(super) fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

pub(super) fn committed() -> (Catalog, importer::content::generate::ContentBundle) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
    let catalog = load_catalog(&dir).unwrap();
    let bundle = load_content(&dir.join("content")).unwrap();
    (catalog, bundle)
}

pub(super) fn assert_invalid(
    catalog: &Catalog,
    bundle: &importer::content::generate::ContentBundle,
    needle: &str,
) {
    let err = validate_bundle(catalog, bundle).unwrap_err();
    let rendered = format!("{err:#}");
    assert!(
        rendered.contains(needle),
        "expected error containing `{needle}`, got: {rendered}"
    );
}
