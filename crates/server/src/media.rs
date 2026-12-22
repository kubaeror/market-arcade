//! Static catalog images served safely from `DATA_DIR/images`.
//!
//! Allowlisted filenames are opened beneath `DATA_DIR/images` after rejecting
//! path separators, `..`, leading dots and NUL. Symlink containment is not
//! canonicalized: production data is baked read-only with no upload/write
//! route; if `DATA_DIR` ever becomes writable/untrusted, canonicalize and
//! reject escaping symlinks before opening.

use std::fs::Metadata;
use std::io;
use std::time::UNIX_EPOCH;

use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::Response;
use futures_util::stream;
use tokio::fs::File;
use tokio::io::AsyncReadExt;

use crate::error::ApiError;
use crate::state::AppState;

/// Cache policy for stable (not content-hashed) catalog filenames.
///
/// Filenames such as `<base_id>.webp` stay the same when an image is replaced
/// by a redeploy, so responses are not marked `immutable`. Clients may cache
/// for a day, then revalidate cheaply via `ETag` (`304 Not Modified`);
/// `stale-while-revalidate` lets them serve stale art briefly while checking.
const CACHE_CONTROL: &str = "public, max-age=86400, stale-while-revalidate=604800";
/// Maximum bytes read from disk per streamed response chunk.
const STREAM_CHUNK_BYTES: usize = 32 * 1024;

fn content_type_for(file: &str) -> Option<&'static str> {
    let extension = std::path::Path::new(file).extension()?.to_str()?;
    if extension.eq_ignore_ascii_case("png") {
        Some("image/png")
    } else if extension.eq_ignore_ascii_case("jpg") || extension.eq_ignore_ascii_case("jpeg") {
        Some("image/jpeg")
    } else if extension.eq_ignore_ascii_case("webp") {
        Some("image/webp")
    } else if extension.eq_ignore_ascii_case("svg") {
        Some("image/svg+xml")
    } else if extension.eq_ignore_ascii_case("gif") {
        Some("image/gif")
    } else {
        None
    }
}

fn image_not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "image_not_found", "Image not found")
}

fn image_unavailable(message: &'static str) -> ApiError {
    ApiError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "image_unavailable",
        message,
    )
}

fn open_image_error(error: &io::Error) -> ApiError {
    if error.kind() == io::ErrorKind::NotFound {
        image_not_found()
    } else {
        image_unavailable("Image could not be read")
    }
}

/// Opens the image and reads its metadata in one blocking hop so headers
/// (`Content-Length`, `ETag`) describe the same file handle that is streamed.
async fn open_image(path: std::path::PathBuf) -> Result<(File, Metadata), ApiError> {
    let opened = tokio::task::spawn_blocking(move || {
        let file = std::fs::File::open(path)?;
        let metadata = file.metadata()?;
        Ok::<_, io::Error>((file, metadata))
    })
    .await
    .map_err(|error| {
        tracing::error!(error = %error, "image open task failed");
        image_unavailable("Image could not be read")
    })?;
    let (file, metadata) = opened.map_err(|error| open_image_error(&error))?;
    Ok((File::from_std(file), metadata))
}

/// Builds a quoted validator from file length and modification time.
///
/// Both values are stable across server restarts for an unchanged file and
/// change on normal replacement (content length or mtime). This is a cheap
/// metadata validator rather than a content hash: a same-length replacement
/// preserving mtime can collide, and a missing/pre-epoch mtime falls back to
/// `0`. Acceptable for baked read-only catalog media.
fn etag_for(metadata: &Metadata) -> String {
    let modified_nanos = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_nanos());
    format!("\"{:x}-{:x}\"", metadata.len(), modified_nanos)
}

/// Checks a single `If-None-Match` field value using weak entity-tag
/// comparison (RFC 9110 §8.8.3.2): optional `W/` prefixes are ignored, `*`
/// matches any current representation, and comma-separated lists are scanned
/// without splitting inside quoted opaque tags.
fn if_none_match_matches(value: &str, current_etag: &str) -> bool {
    let current = current_etag.strip_prefix("W/").unwrap_or(current_etag);
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        while index < bytes.len() && matches!(bytes[index], b' ' | b'\t' | b',') {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        if bytes[index] == b'*' {
            let mut after = index + 1;
            while after < bytes.len() && matches!(bytes[after], b' ' | b'\t') {
                after += 1;
            }
            if after == bytes.len() || bytes[after] == b',' {
                return true;
            }
        }
        let token_start = index;
        if bytes[index..].starts_with(b"W/") {
            index += 2;
        }
        if bytes.get(index) == Some(&b'"') {
            let quote_start = index;
            index += 1;
            while index < bytes.len() && bytes[index] != b'"' {
                index += 1;
            }
            if index < bytes.len() {
                index += 1;
                if &value[quote_start..index] == current {
                    return true;
                }
                while index < bytes.len() && bytes[index] != b',' {
                    index += 1;
                }
                continue;
            }
        }
        // Malformed entry: skip to the next comma so later list items still parse.
        index = token_start;
        while index < bytes.len() && bytes[index] != b',' {
            index += 1;
        }
    }
    false
}

fn if_none_match_header_matches(headers: &HeaderMap, current_etag: &str) -> bool {
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|value| if_none_match_matches(value, current_etag))
}

/// Streams `file` in bounded chunks capped at the declared `len` so in-place
/// growth cannot exceed `Content-Length`.
fn file_body(file: File, len: u64, chunk_size: usize) -> Body {
    let chunk_size = chunk_size.max(1);
    let reader = file.take(len);
    let stream = stream::unfold((reader, false), move |(mut reader, finished)| async move {
        if finished {
            return None;
        }
        let mut buffer = vec![0_u8; chunk_size];
        match reader.read(&mut buffer).await {
            Ok(0) => None,
            Ok(read) => {
                buffer.truncate(read);
                Some((Ok(Bytes::from(buffer)), (reader, false)))
            }
            Err(error) => {
                tracing::warn!(error = %error, "image stream read failed");
                Some((Err(error), (reader, true)))
            }
        }
    });
    Body::from_stream(stream)
}

/// `GET`/`HEAD /images/{file}` — serves allowlisted catalog images with
/// content type, bounded streaming body, quoted `ETag` (length + mtime) and
/// conditional `304` support. Traversal and unknown names are rejected with
/// 404.
///
/// # Errors
///
/// Returns structured `image_not_found` (404) or `image_unavailable` (500)
/// API errors.
pub async fn serve_image(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(file): Path<String>,
) -> Result<Response, ApiError> {
    if file.is_empty()
        || file.contains('/')
        || file.contains('\\')
        || file.contains("..")
        || file.starts_with('.')
        || file.contains('\0')
    {
        return Err(image_not_found());
    }
    if !state.allowed_images.contains(&file) {
        return Err(image_not_found());
    }
    let content_type = content_type_for(&file).ok_or_else(image_not_found)?;
    let path = state.data_dir.join("images").join(&file);
    let (file_handle, metadata) = open_image(path).await?;
    if !metadata.is_file() {
        return Err(image_not_found());
    }
    let etag = etag_for(&metadata);
    if if_none_match_header_matches(&headers, &etag) {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header(header::ETAG, etag)
            .header(header::CACHE_CONTROL, CACHE_CONTROL)
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .body(Body::empty())
            .map_err(|_| image_unavailable("Image response could not be built"));
    }
    let chunk_size = usize::try_from(metadata.len())
        .map_or(STREAM_CHUNK_BYTES, |len| len.clamp(1, STREAM_CHUNK_BYTES));
    let body = if method == Method::HEAD || metadata.len() == 0 {
        Body::empty()
    } else {
        file_body(file_handle, metadata.len(), chunk_size)
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, metadata.len().to_string())
        .header(header::ETAG, etag)
        .header(header::CACHE_CONTROL, CACHE_CONTROL)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(body)
        .map_err(|_| image_unavailable("Image response could not be built"))
}

#[cfg(test)]
mod tests {
    use super::{content_type_for, if_none_match_matches};

    #[test]
    fn content_types_follow_extension() {
        assert_eq!(content_type_for("a.png"), Some("image/png"));
        assert_eq!(content_type_for("a.JPEG"), Some("image/jpeg"));
        assert_eq!(
            content_type_for("placeholder-item.svg"),
            Some("image/svg+xml")
        );
        assert_eq!(content_type_for("a.webp"), Some("image/webp"));
        assert_eq!(content_type_for("a.txt"), None);
    }

    #[test]
    fn if_none_match_handles_wildcard_weak_lists_and_malformed_values() {
        let etag = "\"1a2b-3c4d\"";
        assert!(if_none_match_matches("*", etag));
        assert!(if_none_match_matches(" * ", etag));
        assert!(if_none_match_matches(etag, etag));
        assert!(if_none_match_matches("W/\"1a2b-3c4d\"", etag));
        assert!(if_none_match_matches(
            "\"nope\", W/\"1a2b-3c4d\", \"other\"",
            etag
        ));
        assert!(if_none_match_matches("W/\"other\", \"1a2b-3c4d\"", etag));
        assert!(if_none_match_matches("\"a,b\", \"1a2b-3c4d\"", etag));
        assert!(!if_none_match_matches("\"nope\"", etag));
        assert!(!if_none_match_matches("W/\"nope\"", etag));
        assert!(!if_none_match_matches("", etag));
        assert!(!if_none_match_matches("garbage", etag));
        assert!(!if_none_match_matches("*oops", etag));
    }
}
