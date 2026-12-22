//! Source downloading, on-disk cache, and deterministic snapshot hashing.
//!
//! Network access happens only inside this importer binary during development.
//! Runtime servers load the committed `data/catalog.json` and images instead.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

use crate::source::{
    SourceAgent, SourceBundle, SourceCollectible, SourceCollection, SourceCrate, SourceGraffiti,
    SourceKey, SourceKeychain, SourceMusicKit, SourcePatch, SourceSkin, SourceSticker,
    SourceVariant,
};

/// Pinned ByMykel/CSGO-API commit consumed by default (never floating `main`).
pub const SOURCE_COMMIT_SHA: &str = "8e67bdd5dde05ed70ff3d00b2683685a5ace21a7";
/// English CSGO-API base URL pinned to [`SOURCE_COMMIT_SHA`].
pub const DEFAULT_SOURCE_BASE_URL: &str = "https://raw.githubusercontent.com/ByMykel/CSGO-API/8e67bdd5dde05ed70ff3d00b2683685a5ace21a7/public/api/en/";

/// Source files consumed by the importer, in deterministic sorted order.
pub const SOURCE_FILES: [&str; 12] = [
    "agents.json",
    "collectibles.json",
    "collections.json",
    "crates.json",
    "graffiti.json",
    "keychains.json",
    "keys.json",
    "music_kits.json",
    "patches.json",
    "skins.json",
    "skins_not_grouped.json",
    "stickers.json",
];

/// Newer category datasets that may be absent in older source mirrors; when
/// missing they are treated as empty lists instead of failing the whole load.
pub const OPTIONAL_SOURCE_FILES: [&str; 5] = [
    "agents.json",
    "graffiti.json",
    "keychains.json",
    "music_kits.json",
    "patches.json",
];

fn is_optional(file: &str) -> bool {
    OPTIONAL_SOURCE_FILES.contains(&file)
}

const MAX_SOURCE_BYTES: u64 = 256 * 1024 * 1024;
const SOURCE_TIMEOUT_SECS: u64 = 240;

fn shared_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| ureq::Agent::config_builder().build().into())
}

/// Raw HTTP response payload plus content type.
#[derive(Debug, Clone)]
pub struct Downloaded {
    /// Raw `Content-Type` header value, if present.
    pub content_type: Option<String>,
    /// Response body bytes.
    pub bytes: Vec<u8>,
}

/// Performs a bounded GET request with a global timeout.
///
/// # Errors
///
/// Returns an error for transport failures, non-2xx status codes, or bodies
/// exceeding `max_bytes`.
pub fn http_get(url: &str, max_bytes: u64, timeout_secs: u64) -> Result<Downloaded> {
    let request = shared_agent()
        .get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .build();
    let mut response = request
        .call()
        .with_context(|| format!("request failed for {url}"))?;
    let status = response.status();
    if !(200..300).contains(&status.as_u16()) {
        bail!("request for {url} returned HTTP {}", status.as_u16());
    }
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = response
        .body_mut()
        .with_config()
        .limit(max_bytes)
        .read_to_vec()
        .with_context(|| format!("failed to read response body from {url}"))?;
    Ok(Downloaded {
        content_type,
        bytes,
    })
}

/// Loads all source datasets either from a local directory, cache, or network.
///
/// When `source_dir` is set, files are read directly from it and no network
/// or cache is touched. Otherwise files are cached under
/// `<cache_dir>/source/en/`, refreshed when `refresh` is true, and downloaded
/// from `base_url` when absent (or always when `refresh` is true).
///
/// # Errors
///
/// Returns an error when a required source file is missing, cannot be
/// downloaded/read, or does not match the expected JSON shape.
pub fn load_source(
    source_dir: Option<&Path>,
    cache_dir: &Path,
    base_url: &str,
    refresh: bool,
    offline: bool,
) -> Result<SourceBundle> {
    let mut raw_files: Vec<(String, Vec<u8>)> = Vec::with_capacity(SOURCE_FILES.len());
    let cache_root = cache_dir.join("source").join("en");
    for file in SOURCE_FILES {
        let optional = is_optional(file);
        let bytes = if let Some(dir) = source_dir {
            match std::fs::read(dir.join(file)) {
                Ok(bytes) => bytes,
                Err(_) if optional => {
                    eprintln!("source warning: optional file `{file}` missing, using empty list");
                    b"[]".to_vec()
                }
                Err(err) => {
                    return Err(anyhow::Error::new(err).context(format!(
                        "failed to read source file `{}`",
                        dir.join(file).display()
                    )));
                }
            }
        } else {
            let cached_path: PathBuf = cache_root.join(file);
            if cached_path.is_file() && !refresh {
                std::fs::read(&cached_path)
                    .with_context(|| format!("failed to read cached `{}`", cached_path.display()))?
            } else if offline {
                if optional {
                    eprintln!(
                        "source warning: optional file `{file}` not cached, using empty list"
                    );
                    b"[]".to_vec()
                } else {
                    bail!(
                        "offline mode: source file `{file}` is not cached at `{}`",
                        cached_path.display()
                    );
                }
            } else {
                let url = format!("{}/{}", base_url.trim_end_matches('/'), file);
                eprintln!("downloading {url}");
                match http_get(&url, MAX_SOURCE_BYTES, SOURCE_TIMEOUT_SECS) {
                    Ok(downloaded) => {
                        std::fs::create_dir_all(&cache_root).with_context(|| {
                            format!("failed to create `{}`", cache_root.display())
                        })?;
                        std::fs::write(&cached_path, &downloaded.bytes).with_context(|| {
                            format!("failed to cache `{}`", cached_path.display())
                        })?;
                        downloaded.bytes
                    }
                    Err(err) if optional => {
                        eprintln!(
                            "source warning: optional file `{file}` unavailable ({err:#}), using empty list"
                        );
                        b"[]".to_vec()
                    }
                    Err(err) => return Err(err),
                }
            }
        };
        raw_files.push((file.to_owned(), bytes));
    }
    bundle_from_raw(&raw_files)
}

fn parse_file<T: serde::de::DeserializeOwned>(name: &str, bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).with_context(|| format!("failed to parse `{name}`"))
}

/// Computes a deterministic SHA-256 over sorted filename + byte pairs.
#[must_use]
pub fn snapshot_sha256(files: &[(String, Vec<u8>)]) -> String {
    let mut hasher = Sha256::new();
    let mut sorted: Vec<&(String, Vec<u8>)> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, bytes) in sorted {
        hasher.update(name.as_bytes());
        hasher.update([0_u8]);
        hasher.update(bytes);
        hasher.update([0_u8]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn bundle_from_raw(raw_files: &[(String, Vec<u8>)]) -> Result<SourceBundle> {
    let get = |name: &str| -> Result<&[u8]> {
        raw_files
            .iter()
            .find(|(file, _)| file == name)
            .map(|(_, bytes)| bytes.as_slice())
            .with_context(|| format!("source file `{name}` was not loaded"))
    };
    let snapshot_sha256 = snapshot_sha256(raw_files);
    Ok(SourceBundle {
        skins: parse_file::<Vec<SourceSkin>>("skins.json", get("skins.json")?)?,
        variants: parse_file::<Vec<SourceVariant>>(
            "skins_not_grouped.json",
            get("skins_not_grouped.json")?,
        )?,
        stickers: parse_file::<Vec<SourceSticker>>("stickers.json", get("stickers.json")?)?,
        crates: parse_file::<Vec<SourceCrate>>("crates.json", get("crates.json")?)?,
        keys: parse_file::<Vec<SourceKey>>("keys.json", get("keys.json")?)?,
        collectibles: parse_file::<Vec<SourceCollectible>>(
            "collectibles.json",
            get("collectibles.json")?,
        )?,
        collections: parse_file::<Vec<SourceCollection>>(
            "collections.json",
            get("collections.json")?,
        )?,
        keychains: parse_file::<Vec<SourceKeychain>>("keychains.json", get("keychains.json")?)?,
        agents: parse_file::<Vec<SourceAgent>>("agents.json", get("agents.json")?)?,
        music_kits: parse_file::<Vec<SourceMusicKit>>("music_kits.json", get("music_kits.json")?)?,
        patches: parse_file::<Vec<SourcePatch>>("patches.json", get("patches.json")?)?,
        graffiti: parse_file::<Vec<SourceGraffiti>>("graffiti.json", get("graffiti.json")?)?,
        snapshot_sha256,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::{SOURCE_FILES, load_source, snapshot_sha256};

    fn write_empty_fixture(dir: &std::path::Path) {
        for file in SOURCE_FILES {
            fs::write(dir.join(file), "[]").unwrap();
        }
    }

    #[test]
    fn loads_bundle_from_local_source_dir_without_network() {
        let dir = tempdir().unwrap();
        write_empty_fixture(dir.path());
        let cache = tempdir().unwrap();
        let bundle = load_source(
            Some(dir.path()),
            cache.path(),
            "http://127.0.0.1:9/never-called/",
            true,
            false,
        )
        .unwrap();
        assert!(bundle.skins.is_empty());
        assert_eq!(bundle.snapshot_sha256.len(), 64);
        assert!(
            cache.path().join("source").join("en").read_dir().is_err(),
            "source_dir mode must not write the cache"
        );
    }

    #[test]
    fn snapshot_hash_is_deterministic_and_order_independent() {
        let a = vec![
            ("b.json".to_owned(), b"[]".to_vec()),
            ("a.json".to_owned(), b"[]".to_vec()),
        ];
        let b = vec![
            ("a.json".to_owned(), b"[]".to_vec()),
            ("b.json".to_owned(), b"[]".to_vec()),
        ];
        assert_eq!(snapshot_sha256(&a), snapshot_sha256(&b));
        let mut changed = a.clone();
        changed[0].1 = b"[1]".to_vec();
        assert_ne!(snapshot_sha256(&a), snapshot_sha256(&changed));
    }

    #[test]
    fn offline_mode_fails_when_cache_is_missing() {
        let dir = tempdir().unwrap();
        let err = load_source(None, dir.path(), "http://127.0.0.1:9/", false, true).unwrap_err();
        assert!(err.to_string().contains("offline mode"));
    }
}
