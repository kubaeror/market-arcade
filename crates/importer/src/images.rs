//! Image cache: downloads base item images into `data/images/`.
//!
//! Only the importer ever talks to the network. The catalog stores bare
//! filenames inside `data/images/` and the API serves them locally. Any
//! download failure (or an unsafe id/filename) degrades gracefully to the
//! original SVG placeholder [`PLACEHOLDER_FILENAME`].

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};

use crate::fetch::{Downloaded, http_get};
use crate::model::Catalog;

/// Filename of the original SVG placeholder stored in `data/images/`.
pub const PLACEHOLDER_FILENAME: &str = "placeholder-item.svg";
/// Maximum accepted image payload size in bytes (2 MiB).
pub const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024;
const IMAGE_TIMEOUT_SECS: u64 = 30;

/// Original VAULT730 placeholder artwork (no Valve assets, no external refs).
pub const PLACEHOLDER_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="512" height="384" viewBox="0 0 512 384" role="img" aria-label="VAULT730 item image placeholder">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#12171F"/>
      <stop offset="1" stop-color="#0B0E12"/>
    </linearGradient>
  </defs>
  <rect width="512" height="384" fill="url(#bg)"/>
  <rect x="16" y="16" width="480" height="352" rx="18" fill="none" stroke="#F5C451" stroke-opacity="0.45" stroke-width="2"/>
  <circle cx="256" cy="142" r="58" fill="none" stroke="#39D0C3" stroke-width="3"/>
  <rect x="232" y="140" width="48" height="40" rx="6" fill="none" stroke="#39D0C3" stroke-width="3"/>
  <path d="M244 140v-10a12 12 0 0 1 24 0v10" fill="none" stroke="#39D0C3" stroke-width="3" stroke-linecap="round"/>
  <circle cx="256" cy="160" r="4" fill="#F5C451"/>
  <text x="256" y="260" text-anchor="middle" font-family="Arial, Helvetica, sans-serif" font-size="28" font-weight="700" fill="#F5C451" letter-spacing="3">VAULT730</text>
  <text x="256" y="298" text-anchor="middle" font-family="Arial, Helvetica, sans-serif" font-size="16" fill="#9AA7B8">Item image unavailable</text>
</svg>
"##;

/// Supported image formats accepted from the source CDN.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    /// PNG image (`image/png`).
    Png,
    /// JPEG image (`image/jpeg`).
    Jpeg,
    /// WebP image (`image/webp`).
    Webp,
}

impl ImageKind {
    /// File extension for this image kind.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
        }
    }
}

/// Summary of one image-cache run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageReport {
    /// Images downloaded and stored during this run.
    pub downloaded: usize,
    /// Images reused from `data/images/` without downloading.
    pub existing: usize,
    /// Base items that failed and fell back to an existing file or placeholder.
    pub failed: usize,
    /// Base items that reference the placeholder after this run.
    pub placeholder_used: usize,
    /// Human-readable failure notes (one per failed download).
    pub failures: Vec<String>,
}

/// Parses a Content-Type header into a supported image kind.
#[must_use]
pub fn kind_from_content_type(header: &str) -> Option<ImageKind> {
    let mime = header
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match mime.as_str() {
        "image/png" => Some(ImageKind::Png),
        "image/jpeg" | "image/jpg" => Some(ImageKind::Jpeg),
        "image/webp" => Some(ImageKind::Webp),
        _ => None,
    }
}

fn has_magic(kind: ImageKind, bytes: &[u8]) -> bool {
    match kind {
        ImageKind::Png => bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]),
        ImageKind::Jpeg => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        ImageKind::Webp => bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
    }
}

/// Validates content type, byte size, and magic bytes of a downloaded image.
///
/// # Errors
///
/// Returns a descriptive reason when the content type is missing/unsupported,
/// the payload is empty or too large, or the magic bytes do not match.
pub fn validate_download(
    content_type: Option<&str>,
    bytes: &[u8],
) -> std::result::Result<ImageKind, String> {
    if bytes.is_empty() {
        return Err("empty image body".to_owned());
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(format!(
            "image is {} bytes, above limit {MAX_IMAGE_BYTES}",
            bytes.len()
        ));
    }
    let header = content_type.ok_or_else(|| "missing Content-Type header".to_owned())?;
    let kind = kind_from_content_type(header)
        .ok_or_else(|| format!("unsupported Content-Type `{header}`"))?;
    if !has_magic(kind, bytes) {
        return Err(format!(
            "body magic bytes do not match declared type `{header}`"
        ));
    }
    Ok(kind)
}

/// Checks that a base id is safe to use as a filename stem.
#[must_use]
pub fn is_safe_base_id(base_id: &str) -> bool {
    !base_id.is_empty()
        && base_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

fn existing_image(images_dir: &Path, base_id: &str) -> Option<String> {
    for extension in ["png", "jpg", "webp"] {
        let filename = format!("{base_id}.{extension}");
        let path = images_dir.join(&filename);
        if path
            .metadata()
            .is_ok_and(|meta| meta.is_file() && meta.len() > 0)
        {
            return Some(filename);
        }
    }
    None
}

fn write_placeholder(images_dir: &Path) -> Result<()> {
    let path = images_dir.join(PLACEHOLDER_FILENAME);
    if std::fs::read(&path)
        .ok()
        .is_some_and(|existing| existing == PLACEHOLDER_SVG.as_bytes())
    {
        return Ok(());
    }
    std::fs::write(&path, PLACEHOLDER_SVG)
        .with_context(|| format!("failed to write placeholder into {}", images_dir.display()))
}

/// Downloads an image URL with the shared size/time bounds.
///
/// # Errors
///
/// Returns a descriptive string for transport or HTTP failures.
pub fn fetch_remote_image(url: &str) -> std::result::Result<Downloaded, String> {
    let limit = u64::try_from(MAX_IMAGE_BYTES)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    http_get(url, limit, IMAGE_TIMEOUT_SECS).map_err(|err| format!("{err:#}"))
}

/// Caches base item images and propagates filenames to SKUs and containers.
///
/// `fetch` is injected so tests can run without network access. Existing files
/// are reused unless `refresh` is true; when offline or a download fails, the
/// existing file is kept or [`PLACEHOLDER_FILENAME`] is used.
///
/// # Errors
///
/// Fails on filesystem errors creating `images_dir` or writing the placeholder,
/// or if a catalog reference is structurally inconsistent.
pub fn ensure_images(
    catalog: &mut Catalog,
    image_sources: &BTreeMap<String, String>,
    images_dir: &Path,
    refresh: bool,
    offline: bool,
    fetch: &mut dyn FnMut(&str) -> std::result::Result<Downloaded, String>,
) -> Result<ImageReport> {
    std::fs::create_dir_all(images_dir)
        .with_context(|| format!("failed to create image directory {}", images_dir.display()))?;
    write_placeholder(images_dir)?;
    let mut report = ImageReport::default();
    let mut base_images: BTreeMap<String, String> = BTreeMap::new();
    for item in &mut catalog.base_items {
        if !is_safe_base_id(&item.id) {
            report.failed += 1;
            report
                .failures
                .push(format!("{}: unsafe base id for filename", item.id));
            use_existing_or_placeholder(item, None, &mut report, &mut base_images);
            continue;
        }
        let current_existing = existing_image(images_dir, &item.id);
        if let Some(filename) = &current_existing
            && (offline || !refresh)
        {
            item.image.clone_from(filename);
            report.existing += 1;
            base_images.insert(item.id.clone(), item.image.clone());
            continue;
        }
        let source_url = image_sources.get(&item.id).map_or("", String::as_str);
        if offline || source_url.is_empty() {
            report.failed += 1;
            let reason = if offline {
                "offline mode".to_owned()
            } else {
                "no source image URL".to_owned()
            };
            report.failures.push(format!("{}: {reason}", item.id));
            use_existing_or_placeholder(item, current_existing, &mut report, &mut base_images);
            continue;
        }
        match fetch(source_url) {
            Ok(downloaded) => {
                match validate_download(downloaded.content_type.as_deref(), &downloaded.bytes) {
                    Ok(kind) => {
                        let filename = format!("{}.{}", item.id, kind.extension());
                        let path = images_dir.join(&filename);
                        if let Err(err) = std::fs::write(&path, &downloaded.bytes) {
                            report.failed += 1;
                            report
                                .failures
                                .push(format!("{}: write failed: {err}", item.id));
                            use_existing_or_placeholder(
                                item,
                                current_existing,
                                &mut report,
                                &mut base_images,
                            );
                            continue;
                        }
                        for extension in ["png", "jpg", "webp"] {
                            let other = format!("{}.{extension}", item.id);
                            if other != filename {
                                let _ = std::fs::remove_file(images_dir.join(other));
                            }
                        }
                        item.image.clone_from(&filename);
                        report.downloaded += 1;
                        base_images.insert(item.id.clone(), item.image.clone());
                    }
                    Err(reason) => {
                        report.failed += 1;
                        report.failures.push(format!("{}: {reason}", item.id));
                        use_existing_or_placeholder(
                            item,
                            current_existing,
                            &mut report,
                            &mut base_images,
                        );
                    }
                }
            }
            Err(reason) => {
                report.failed += 1;
                report.failures.push(format!("{}: {reason}", item.id));
                use_existing_or_placeholder(item, current_existing, &mut report, &mut base_images);
            }
        }
    }
    for sku in &mut catalog.skus {
        let image = base_images.get(&sku.base_id).with_context(|| {
            format!("SKU `{}` references missing base `{}`", sku.id, sku.base_id)
        })?;
        sku.image.clone_from(image);
    }
    for container in &mut catalog.containers {
        let image = base_images
            .get(&container.base_id)
            .with_context(|| format!("container `{}` references missing base", container.id))?;
        container.image.clone_from(image);
    }
    Ok(report)
}

fn use_existing_or_placeholder(
    item: &mut crate::model::BaseItem,
    existing: Option<String>,
    report: &mut ImageReport,
    base_images: &mut BTreeMap<String, String>,
) {
    if let Some(filename) = existing {
        item.image = filename;
        report.existing += 1;
    } else {
        PLACEHOLDER_FILENAME.clone_into(&mut item.image);
        report.placeholder_used += 1;
    }
    base_images.insert(item.id.clone(), item.image.clone());
}

/// Ensures the image cache using the real network fetcher.
///
/// # Errors
///
/// Propagates filesystem/catalog consistency errors from [`ensure_images`].
pub fn ensure_images_online(
    catalog: &mut Catalog,
    image_sources: &BTreeMap<String, String>,
    images_dir: &Path,
    refresh: bool,
    offline: bool,
) -> Result<ImageReport> {
    ensure_images(
        catalog,
        image_sources,
        images_dir,
        refresh,
        offline,
        &mut |url| fetch_remote_image(url),
    )
}

#[cfg(test)]
mod placeholder_tests {
    use super::{PLACEHOLDER_FILENAME, PLACEHOLDER_SVG, write_placeholder};

    #[test]
    fn placeholder_is_written_only_when_missing_or_changed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PLACEHOLDER_FILENAME);
        assert!(!path.exists());
        write_placeholder(dir.path()).unwrap();
        let first = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        write_placeholder(dir.path()).unwrap();
        let second = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(first, second, "unchanged placeholder must not be rewritten");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), PLACEHOLDER_SVG);
        std::fs::write(&path, "<svg/>").unwrap();
        write_placeholder(dir.path()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), PLACEHOLDER_SVG);
    }
}
