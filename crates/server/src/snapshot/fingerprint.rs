//! Streaming FNV-1a snapshot fingerprinting and byte counting.

use std::io::{self, Write};

use serde_json::Value;

struct FnvWriter {
    hash: u64,
    len: u64,
}

impl FnvWriter {
    fn new() -> Self {
        Self {
            hash: 0xCBF2_9CE4_8422_2325,
            len: 0,
        }
    }
}

impl Write for FnvWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        for &byte in buf {
            self.hash ^= u64::from(byte);
            self.hash = self.hash.wrapping_mul(0x0000_0100_0000_01B3);
        }
        self.len = self
            .len
            .saturating_add(u64::try_from(buf.len()).unwrap_or(u64::MAX));
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Deterministic 64-bit FNV-1a fingerprint of a serialized snapshot payload,
/// plus the serialized byte length. Streams the JSON encoding into the hash
/// without allocating an intermediate byte vector; the byte stream is
/// identical to `serde_json::to_vec(value)`.
///
/// # Errors
///
/// Returns the underlying `serde_json` error when the value cannot be encoded.
pub fn snapshot_fingerprint_with_len(value: &Value) -> Result<(u64, u64), serde_json::Error> {
    let mut writer = FnvWriter::new();
    serde_json::to_writer(&mut writer, value)?;
    Ok((writer.hash, writer.len))
}

/// Deterministic 64-bit FNV-1a fingerprint of a serialized snapshot payload.
///
/// # Errors
///
/// Returns the underlying `serde_json` error when the value cannot be encoded.
pub fn snapshot_fingerprint(value: &Value) -> Result<u64, serde_json::Error> {
    snapshot_fingerprint_with_len(value).map(|(hash, _)| hash)
}
