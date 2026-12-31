//! Structured codec errors; corrupted/truncated/unknown payloads never panic.

/// Structured snapshot/delta codec errors.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodecError {
    /// Envelope shorter than the fixed header.
    #[error("snapshot header truncated: expected {expected} bytes, got {actual}")]
    TruncatedHeader {
        /// Required header size.
        expected: usize,
        /// Available bytes.
        actual: usize,
    },
    /// Envelope magic bytes are not `V730SNAP`/`V730DLTA`.
    #[error("invalid snapshot magic")]
    InvalidMagic,
    /// Envelope format version is not supported by this build.
    #[error("unsupported snapshot envelope format version {found} (supported {supported})")]
    UnsupportedFormatVersion {
        /// Version found in the header.
        found: u16,
        /// Version supported by this build.
        supported: u16,
    },
    /// Compression codec id is unknown.
    #[error("unsupported snapshot compression codec {found}")]
    UnsupportedCodec {
        /// Codec id found in the header.
        found: u8,
    },
    /// Reserved header flags are non-zero.
    #[error("unsupported snapshot envelope flags 0x{flags:02x}")]
    UnsupportedFlags {
        /// Flags byte found in the header.
        flags: u8,
    },
    /// Snapshot schema version is outside the supported range.
    #[error("unsupported snapshot schema version {found} (supported {minimum}..={maximum})")]
    UnsupportedSchemaVersion {
        /// Schema version found in the header/payload.
        found: u32,
        /// Oldest supported schema version.
        minimum: u32,
        /// Newest supported schema version.
        maximum: u32,
    },
    /// Schema version field is not a valid positive integer.
    #[error("invalid snapshot schema_version: {0}")]
    InvalidSchemaVersion(String),
    /// Revision field is missing or not a positive integer.
    #[error("invalid snapshot revision: {0}")]
    InvalidRevision(String),
    /// Declared compressed length does not match available payload bytes.
    #[error("snapshot payload length mismatch: declared {declared} bytes, actual {actual} bytes")]
    LengthMismatch {
        /// Length declared in the header.
        declared: u64,
        /// Actual length observed.
        actual: u64,
    },
    /// Declared lengths exceed codec safety bounds.
    #[error("snapshot payload too large: {bytes} bytes exceeds limit {maximum}")]
    PayloadTooLarge {
        /// Declared or actual size.
        bytes: u64,
        /// Allowed maximum.
        maximum: u64,
    },
    /// Declared uncompressed length exceeds the decompression-bomb bound.
    #[error("snapshot decompression bomb rejected: declared {declared} bytes > limit {maximum}")]
    DecompressionBomb {
        /// Declared uncompressed length.
        declared: u64,
        /// Allowed maximum.
        maximum: u64,
    },
    /// CRC-32 checksum of compressed payload does not match the header.
    #[error("snapshot checksum mismatch: header 0x{expected:08x}, actual 0x{actual:08x}")]
    ChecksumMismatch {
        /// Checksum stored in the header.
        expected: u32,
        /// Checksum computed from compressed payload.
        actual: u32,
    },
    /// zstd compression failed.
    #[error("snapshot compression failed: {0}")]
    CompressionFailed(String),
    /// zstd decompression failed or payload was truncated/corrupt.
    #[error("snapshot decompression failed: {0}")]
    DecompressionFailed(String),
    /// FNV-1a fingerprint of uncompressed payload does not match the header.
    #[error("snapshot fingerprint mismatch: header 0x{expected:016x}, actual 0x{actual:016x}")]
    FingerprintMismatch {
        /// Fingerprint stored in the header.
        expected: u64,
        /// Fingerprint computed from uncompressed payload.
        actual: u64,
    },
    /// Payload JSON could not be serialized.
    #[error("snapshot serialization failed: {0}")]
    Serialization(String),
    /// Payload bytes were not valid UTF-8 JSON.
    #[error("snapshot payload is not valid JSON: {0}")]
    InvalidJson(String),
    /// Snapshot JSON payload must be an object.
    #[error("snapshot payload must be a JSON object")]
    NotAnObject,
    /// Required envelope payload field is missing or malformed.
    #[error("invalid snapshot payload field: {0}")]
    InvalidPayload(String),
    /// Envelope header schema version differs from the embedded payload.
    #[error("snapshot schema version mismatch: header {header}, payload {payload}")]
    SchemaMismatch {
        /// Schema version in the envelope header.
        header: u32,
        /// Schema version embedded in JSON.
        payload: u32,
    },
    /// Envelope header revision differs from the embedded payload.
    #[error("snapshot revision mismatch: header {header}, payload {payload}")]
    RevisionMismatch {
        /// Revision in the envelope header.
        header: u64,
        /// Revision embedded in JSON.
        payload: u64,
    },
}
