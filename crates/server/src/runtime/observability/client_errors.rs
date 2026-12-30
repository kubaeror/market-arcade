//! Client error report sanitization.

use crate::runtime::observability::types::ClientErrorReport;
use crate::runtime::trace_util::sanitize_path_for_log;

/// Maximum accepted client error message length in characters.
pub const CLIENT_ERROR_MESSAGE_CHARS: usize = 500;
/// Maximum accepted client error stack/component stack length in characters.
pub const CLIENT_ERROR_STACK_CHARS: usize = 2_000;

/// Sanitized client error report ready for warn-level logging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizedClientError {
    /// Truncated, control-character-free error message.
    pub message: String,
    /// Optional truncated stack trace.
    pub stack: Option<String>,
    /// Optional truncated React component stack.
    pub component_stack: Option<String>,
    /// Optional sanitized page path (no query/fragment, no code segments).
    pub path: Option<String>,
}

fn clean_text(raw: &str) -> String {
    raw.chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// Validates and sanitizes a client error report without storing it.
///
/// # Errors
///
/// Returns an error message when the required `message` is empty after
/// trimming/sanitizing.
pub fn sanitize_client_error(
    report: &ClientErrorReport,
) -> Result<SanitizedClientError, &'static str> {
    let message = truncate_chars(
        clean_text(&report.message).trim(),
        CLIENT_ERROR_MESSAGE_CHARS,
    );
    if message.is_empty() {
        return Err("message must not be empty");
    }
    let stack = report
        .stack
        .as_deref()
        .map(|raw| truncate_chars(&clean_text(raw), CLIENT_ERROR_STACK_CHARS))
        .filter(|value| !value.trim().is_empty());
    let component_stack = report
        .component_stack
        .as_deref()
        .map(|raw| truncate_chars(&clean_text(raw), CLIENT_ERROR_STACK_CHARS))
        .filter(|value| !value.trim().is_empty());
    let path = report
        .path
        .as_deref()
        .filter(|raw| !raw.trim().is_empty())
        .map(sanitize_path_for_log);
    Ok(SanitizedClientError {
        message,
        stack,
        component_stack,
        path,
    })
}
