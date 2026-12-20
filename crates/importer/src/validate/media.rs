//! Image existence, filename safety and magic-byte validation.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::model::Catalog;

pub(super) fn validate_images(catalog: &Catalog, images_dir: &Path) -> Result<usize> {
    let placeholder_path = images_dir.join(crate::images::PLACEHOLDER_FILENAME);
    let placeholder = std::fs::read(&placeholder_path)
        .with_context(|| format!("missing placeholder image `{}`", placeholder_path.display()))?;
    if !placeholder.starts_with(b"<svg") {
        bail!("placeholder image is not an SVG document");
    }
    let mut referenced = BTreeSet::new();
    for base in &catalog.base_items {
        if !referenced.insert(base.image.as_str()) {
            continue;
        }
        let path = images_dir.join(&base.image);
        let bytes = std::fs::read(&path)
            .with_context(|| format!("base `{}` image `{}` is missing", base.id, base.image))?;
        if bytes.is_empty() {
            bail!("image `{}` is empty", base.image);
        }
        let image = base.image.as_str();
        let extension = Path::new(image)
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("");
        match extension {
            "png" => {
                if !bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
                    bail!("image `{image}` is not a valid PNG");
                }
            }
            "jpg" | "jpeg" => {
                if !bytes.starts_with(&[0xff, 0xd8, 0xff]) {
                    bail!("image `{image}` is not a valid JPEG");
                }
            }
            "webp" => {
                if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
                    bail!("image `{image}` is not a valid WebP");
                }
            }
            "svg" => {
                if !bytes.starts_with(b"<svg") {
                    bail!("image `{image}` is not a valid SVG");
                }
            }
            _ => bail!("image `{image}` has unsupported extension"),
        }
    }
    Ok(referenced.len())
}
