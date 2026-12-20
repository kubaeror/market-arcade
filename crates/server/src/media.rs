//! Static catalog images served safely from `DATA_DIR/images`.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::Response;

use crate::error::ApiError;
use crate::state::AppState;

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

/// `GET /images/{file}` — serves allowlisted catalog images with content type
/// and cache headers. Traversal and unknown names are rejected with 404.
///
/// # Errors
///
/// Returns structured `image_not_found` (404) or `image_unavailable` (500)
/// API errors.
pub async fn serve_image(
    State(state): State<AppState>,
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
    let bytes = tokio::fs::read(&path).await.map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            image_not_found()
        } else {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "image_unavailable",
                "Image could not be read",
            )
        }
    })?;
    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "public, max-age=86400")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(Body::from(bytes))
        .map_err(|_| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "image_unavailable",
                "Image response could not be built",
            )
        })?;
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::content_type_for;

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
}
