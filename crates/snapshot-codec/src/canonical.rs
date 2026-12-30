//! Fast canonical JSON encoding with sorted object keys.
//!
//! Produces canonical JSON bytes (sorted object keys, compact formatting)
//! byte-identical to `serde_json::to_vec(&serde_json::to_value(value))` for
//! world-shaped values without building an intermediate [`serde_json::Value`]
//! tree.
//!
//! Unlike `serde_json::to_value`, it formats `f32` values directly as `f32`
//! (not widened through `f64`) and rejects float map keys and other map-key
//! kinds unsupported by its key serializer.

use std::cell::RefCell;
use std::fmt;

use serde::ser::{
    self, Serialize, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant,
    SerializeTuple, SerializeTupleStruct, SerializeTupleVariant, Serializer,
};

/// Canonical JSON encoding error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanonicalError(String);

impl CanonicalError {
    /// Creates a canonical serialization error with `message`.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for CanonicalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CanonicalError {}

impl ser::Error for CanonicalError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self(msg.to_string())
    }
}

type Result<T> = std::result::Result<T, CanonicalError>;

/// Canonical JSON bytes plus the FNV-1a fingerprint of those bytes.
#[derive(Debug)]
pub struct CanonicalJson {
    /// Canonical compact JSON bytes (sorted keys at every object level).
    pub bytes: Vec<u8>,
    /// FNV-1a 64-bit fingerprint of `bytes`.
    pub fingerprint: u64,
}

/// Reusable scratch allocations across nested canonical containers.
///
/// `RefCell` lets recursive serializers borrow a scratch buffer only for the
/// non-recursive take/return operations while sharing an immutable pool
/// reference through all compound serializer lifetimes.
pub struct ScratchPool {
    inner: RefCell<ScratchPoolInner>,
}

#[derive(Default)]
struct ScratchPoolInner {
    buffers: Vec<Vec<u8>>,
    field_records: Vec<Vec<FieldRecord>>,
    map_records: Vec<Vec<MapRecord>>,
}

impl Default for ScratchPool {
    fn default() -> Self {
        Self::new()
    }
}

impl ScratchPool {
    /// Creates an empty scratch pool.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: RefCell::new(ScratchPoolInner::default()),
        }
    }

    fn take_buffer(&self, capacity: usize) -> Vec<u8> {
        let mut inner = self.inner.borrow_mut();
        if let Some(mut buffer) = inner.buffers.pop() {
            buffer.clear();
            if buffer.capacity() < capacity {
                buffer.reserve(capacity);
            }
            buffer
        } else {
            Vec::with_capacity(capacity)
        }
    }

    fn return_buffer(&self, mut buffer: Vec<u8>) {
        buffer.clear();
        let mut inner = self.inner.borrow_mut();
        if inner.buffers.len() < 32 {
            inner.buffers.push(buffer);
        }
    }

    fn take_field_records(&self, capacity: usize) -> Vec<FieldRecord> {
        let mut inner = self.inner.borrow_mut();
        if let Some(mut records) = inner.field_records.pop() {
            records.clear();
            if records.capacity() < capacity {
                records.reserve(capacity);
            }
            records
        } else {
            Vec::with_capacity(capacity)
        }
    }

    fn return_field_records(&self, mut records: Vec<FieldRecord>) {
        records.clear();
        let mut inner = self.inner.borrow_mut();
        if inner.field_records.len() < 32 {
            inner.field_records.push(records);
        }
    }

    fn take_map_records(&self, capacity: usize) -> Vec<MapRecord> {
        let mut inner = self.inner.borrow_mut();
        if let Some(mut records) = inner.map_records.pop() {
            records.clear();
            if records.capacity() < capacity {
                records.reserve(capacity);
            }
            records
        } else {
            Vec::with_capacity(capacity)
        }
    }

    fn return_map_records(&self, mut records: Vec<MapRecord>) {
        records.clear();
        let mut inner = self.inner.borrow_mut();
        if inner.map_records.len() < 32 {
            inner.map_records.push(records);
        }
    }
}

#[allow(clippy::cast_possible_truncation)]
const fn make_two_digit_table() -> [u8; 200] {
    let mut table = [0u8; 200];
    let mut value = 0usize;
    while value < 100 {
        table[value * 2] = b'0' + (value / 10) as u8;
        table[value * 2 + 1] = b'0' + (value % 10) as u8;
        value += 1;
    }
    table
}

const TWO_DIGITS: [u8; 200] = make_two_digit_table();

#[allow(clippy::cast_possible_truncation)]
fn push_u64(out: &mut Vec<u8>, mut value: u64) {
    let mut buf = [0u8; 20];
    let mut index = buf.len();
    while value >= 100 {
        let remainder = (value % 100) as usize;
        value /= 100;
        index -= 2;
        buf[index] = TWO_DIGITS[remainder * 2];
        buf[index + 1] = TWO_DIGITS[remainder * 2 + 1];
    }
    if value < 10 {
        index -= 1;
        buf[index] = b'0' + value as u8;
    } else {
        let remainder = value as usize;
        index -= 2;
        buf[index] = TWO_DIGITS[remainder * 2];
        buf[index + 1] = TWO_DIGITS[remainder * 2 + 1];
    }
    out.extend_from_slice(&buf[index..]);
}

fn push_i64(out: &mut Vec<u8>, value: i64) {
    if value < 0 {
        out.push(b'-');
        let magnitude = value.unsigned_abs();
        push_u64(out, magnitude);
    } else {
        push_u64(out, value.cast_unsigned());
    }
}

const ESCAPE_LOOKUP: [u8; 256] = make_escape_lookup();

const fn make_escape_lookup() -> [u8; 256] {
    let mut table = [0u8; 256];
    let mut index = 0usize;
    while index < 256 {
        table[index] = if index < 0x20 {
            match index {
                0x08 => b'b',
                0x09 => b't',
                0x0A => b'n',
                0x0C => b'f',
                0x0D => b'r',
                _ => b'u',
            }
        } else if index == b'"' as usize {
            b'"'
        } else if index == b'\\' as usize {
            b'\\'
        } else {
            0
        };
        index += 1;
    }
    table
}

#[inline]
fn has_zero_byte(value: u64) -> bool {
    const ONES: u64 = 0x0101_0101_0101_0101;
    const HIGHS: u64 = 0x8080_8080_8080_8080;
    (value.wrapping_sub(ONES) & !value & HIGHS) != 0
}

#[inline]
fn word_has_json_escape(word: u64) -> bool {
    // Exact shortcut for bytes < 0x20: only those have all top three bits
    // clear. False positives are harmless (the per-byte path re-checks), but
    // the check must never miss a byte that needs escaping.
    has_zero_byte(word & 0xE0E0_E0E0_E0E0_E0E0)
        || has_zero_byte(word ^ 0x2222_2222_2222_2222)
        || has_zero_byte(word ^ 0x5C5C_5C5C_5C5C_5C5C)
}

#[inline]
fn push_escape_sequence(out: &mut Vec<u8>, byte: u8, escape: u8) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    if escape == b'u' {
        out.extend_from_slice(b"\\u00");
        out.push(HEX[(byte >> 4) as usize]);
        out.push(HEX[(byte & 0x0F) as usize]);
    } else {
        out.push(b'\\');
        out.push(escape);
    }
}

fn push_escaped_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    out.push(b'"');
    let len = bytes.len();
    let mut start = 0usize;
    let mut index = 0usize;
    while index + 8 <= len {
        let mut chunk = [0u8; 8];
        chunk.copy_from_slice(&bytes[index..index + 8]);
        if !word_has_json_escape(u64::from_le_bytes(chunk)) {
            index += 8;
            continue;
        }
        let end = index + 8;
        while index < end {
            let byte = bytes[index];
            let escape = ESCAPE_LOOKUP[byte as usize];
            if escape != 0 {
                if index > start {
                    out.extend_from_slice(&bytes[start..index]);
                }
                push_escape_sequence(out, byte, escape);
                start = index + 1;
            }
            index += 1;
        }
    }
    while index < len {
        let byte = bytes[index];
        let escape = ESCAPE_LOOKUP[byte as usize];
        if escape != 0 {
            if index > start {
                out.extend_from_slice(&bytes[start..index]);
            }
            push_escape_sequence(out, byte, escape);
            start = index + 1;
        }
        index += 1;
    }
    if start < len {
        out.extend_from_slice(&bytes[start..]);
    }
    out.push(b'"');
}

/// Appends `value` as a canonical escaped JSON string (including quotes).
pub fn push_escaped_str(out: &mut Vec<u8>, value: &str) {
    push_escaped_bytes(out, value.as_bytes());
}

/// Returns the encoded byte length of `bytes` as a canonical JSON string
/// (including surrounding quotes).
#[must_use]
pub fn escaped_json_str_len(bytes: &[u8]) -> usize {
    let mut len = 2usize;
    for &byte in bytes {
        len += match ESCAPE_LOOKUP[byte as usize] {
            0 => 1,
            b'u' => 6,
            _ => 2,
        };
    }
    len
}

fn push_f64(out: &mut Vec<u8>, value: f64) -> Result<()> {
    serde_json::to_writer(out, &value).map_err(|err| CanonicalError(err.to_string()))
}

fn push_f32(out: &mut Vec<u8>, value: f32) -> Result<()> {
    serde_json::to_writer(out, &value).map_err(|err| CanonicalError(err.to_string()))
}

struct CanonicalSerializer<'a> {
    out: &'a mut Vec<u8>,
    pool: &'a ScratchPool,
    pending_struct_skip: &'static [&'static str],
}

impl<'a> CanonicalSerializer<'a> {
    fn new(
        out: &'a mut Vec<u8>,
        pool: &'a ScratchPool,
        pending_struct_skip: &'static [&'static str],
    ) -> Self {
        Self {
            out,
            pool,
            pending_struct_skip,
        }
    }

    fn child<'b>(out: &'b mut Vec<u8>, pool: &'b ScratchPool) -> CanonicalSerializer<'b> {
        CanonicalSerializer::new(out, pool, &[])
    }
}

#[derive(Debug)]
struct FieldRecord {
    key: &'static str,
    start: usize,
    end: usize,
}

struct StructSer<'a> {
    out: &'a mut Vec<u8>,
    pool: &'a ScratchPool,
    skip_fields: &'static [&'static str],
    values: Vec<u8>,
    records: Vec<FieldRecord>,
}

impl StructSer<'_> {
    fn finish(self) {
        let StructSer {
            out,
            pool,
            values,
            mut records,
            ..
        } = self;
        if records.len() > 1 {
            records.sort_by(|left, right| left.key.cmp(right.key));
        }
        out.push(b'{');
        for (index, record) in records.iter().enumerate() {
            if index > 0 {
                out.push(b',');
            }
            push_escaped_str(out, record.key);
            out.push(b':');
            out.extend_from_slice(&values[record.start..record.end]);
        }
        out.push(b'}');
        pool.return_buffer(values);
        pool.return_field_records(records);
    }
}

impl SerializeStruct for StructSer<'_> {
    type Ok = ();
    type Error = CanonicalError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<()> {
        if !self.skip_fields.is_empty() && self.skip_fields.contains(&key) {
            return Ok(());
        }
        let start = self.values.len();
        let serializer = CanonicalSerializer::child(&mut self.values, self.pool);
        value.serialize(serializer)?;
        let end = self.values.len();
        self.records.push(FieldRecord { key, start, end });
        Ok(())
    }

    fn end(self) -> Result<()> {
        self.finish();
        Ok(())
    }
}

struct StructVariantSer<'a> {
    variant: &'static str,
    inner: StructSer<'a>,
}

impl SerializeStructVariant for StructVariantSer<'_> {
    type Ok = ();
    type Error = CanonicalError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<()> {
        self.inner.serialize_field(key, value)
    }

    fn end(self) -> Result<()> {
        let StructSer {
            out,
            pool,
            values,
            mut records,
            ..
        } = self.inner;
        if records.len() > 1 {
            records.sort_by(|left, right| left.key.cmp(right.key));
        }
        out.push(b'{');
        push_escaped_str(out, self.variant);
        out.extend_from_slice(b":{");
        for (index, record) in records.iter().enumerate() {
            if index > 0 {
                out.push(b',');
            }
            push_escaped_str(out, record.key);
            out.push(b':');
            out.extend_from_slice(&values[record.start..record.end]);
        }
        out.extend_from_slice(b"}}");
        pool.return_buffer(values);
        pool.return_field_records(records);
        Ok(())
    }
}

#[derive(Debug)]
struct MapRecord {
    key_start: usize,
    key_end: usize,
    entry_start: usize,
    entry_end: usize,
}

/// Map serializer that speculatively streams entries directly into its parent
/// buffer while keys arrive in canonical order. Sorted maps (all world
/// `BTreeMap`s) therefore avoid an intermediate value/keys copy; unsorted maps
/// fall back to sorting the recorded ranges once at `end`.
struct MapSer<'a> {
    out: &'a mut Vec<u8>,
    pool: &'a ScratchPool,
    keys: Vec<u8>,
    records: Vec<MapRecord>,
    current_key: Option<(usize, usize)>,
    sorted: bool,
    map_start: usize,
}

impl SerializeMap for MapSer<'_> {
    type Ok = ();
    type Error = CanonicalError;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<()> {
        let start = self.keys.len();
        key.serialize(KeySerializer {
            out: &mut self.keys,
        })?;
        self.current_key = Some((start, self.keys.len()));
        Ok(())
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<()> {
        let (key_start, key_end) = self
            .current_key
            .take()
            .ok_or_else(|| CanonicalError("map value serialized before key".to_string()))?;
        if !self.records.is_empty() {
            self.out.push(b',');
        }
        let entry_start = self.out.len();
        push_escaped_bytes(&mut *self.out, &self.keys[key_start..key_end]);
        self.out.push(b':');
        let serializer = CanonicalSerializer::child(&mut *self.out, self.pool);
        value.serialize(serializer)?;
        let entry_end = self.out.len();
        if let Some(previous) = self.records.last()
            && self.keys[previous.key_start..previous.key_end] > self.keys[key_start..key_end]
        {
            self.sorted = false;
        }
        self.records.push(MapRecord {
            key_start,
            key_end,
            entry_start,
            entry_end,
        });
        Ok(())
    }

    fn end(self) -> Result<()> {
        let MapSer {
            out,
            pool,
            keys,
            mut records,
            sorted,
            map_start,
            ..
        } = self;
        if !sorted {
            records.sort_by(|left, right| {
                keys[left.key_start..left.key_end].cmp(&keys[right.key_start..right.key_end])
            });
            let region_start = map_start + 1;
            let region_len = out.len().saturating_sub(region_start);
            let mut buffered = pool.take_buffer(region_len);
            buffered.extend_from_slice(&out[region_start..]);
            out.truncate(region_start);
            for (index, record) in records.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                out.extend_from_slice(
                    &buffered[record.entry_start - region_start..record.entry_end - region_start],
                );
            }
            pool.return_buffer(buffered);
        }
        out.push(b'}');
        pool.return_buffer(keys);
        pool.return_map_records(records);
        Ok(())
    }
}

struct SeqSer<'a> {
    out: &'a mut Vec<u8>,
    pool: &'a ScratchPool,
    first: bool,
    close: &'static [u8],
}

impl SeqSer<'_> {
    fn start(out: &mut Vec<u8>) {
        out.push(b'[');
    }

    fn element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<()> {
        if !self.first {
            self.out.push(b',');
        }
        self.first = false;
        let serializer = CanonicalSerializer::child(&mut *self.out, self.pool);
        value.serialize(serializer)
    }

    fn finish(self) {
        self.out.extend_from_slice(self.close);
    }
}

impl SerializeSeq for SeqSer<'_> {
    type Ok = ();
    type Error = CanonicalError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<()> {
        self.element(value)
    }

    fn end(self) -> Result<()> {
        self.finish();
        Ok(())
    }
}

impl SerializeTuple for SeqSer<'_> {
    type Ok = ();
    type Error = CanonicalError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<()> {
        self.element(value)
    }

    fn end(self) -> Result<()> {
        self.finish();
        Ok(())
    }
}

impl SerializeTupleStruct for SeqSer<'_> {
    type Ok = ();
    type Error = CanonicalError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<()> {
        self.element(value)
    }

    fn end(self) -> Result<()> {
        self.finish();
        Ok(())
    }
}

struct TupleVariantSer<'a> {
    seq: SeqSer<'a>,
}

impl SerializeTupleVariant for TupleVariantSer<'_> {
    type Ok = ();
    type Error = CanonicalError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<()> {
        self.seq.element(value)
    }

    fn end(self) -> Result<()> {
        let SeqSer { out, close, .. } = self.seq;
        out.extend_from_slice(close);
        out.push(b'}');
        Ok(())
    }
}

struct KeySerializer<'a> {
    out: &'a mut Vec<u8>,
}

impl Serializer for KeySerializer<'_> {
    type Ok = ();
    type Error = CanonicalError;
    type SerializeSeq = ser::Impossible<(), CanonicalError>;
    type SerializeTuple = ser::Impossible<(), CanonicalError>;
    type SerializeTupleStruct = ser::Impossible<(), CanonicalError>;
    type SerializeTupleVariant = ser::Impossible<(), CanonicalError>;
    type SerializeMap = ser::Impossible<(), CanonicalError>;
    type SerializeStruct = ser::Impossible<(), CanonicalError>;
    type SerializeStructVariant = ser::Impossible<(), CanonicalError>;

    fn serialize_bool(self, value: bool) -> Result<()> {
        self.out
            .extend_from_slice(if value { b"true" } else { b"false" });
        Ok(())
    }

    fn serialize_i8(self, value: i8) -> Result<()> {
        push_i64(self.out, i64::from(value));
        Ok(())
    }

    fn serialize_i16(self, value: i16) -> Result<()> {
        push_i64(self.out, i64::from(value));
        Ok(())
    }

    fn serialize_i32(self, value: i32) -> Result<()> {
        push_i64(self.out, i64::from(value));
        Ok(())
    }

    fn serialize_i64(self, value: i64) -> Result<()> {
        push_i64(self.out, value);
        Ok(())
    }

    fn serialize_i128(self, value: i128) -> Result<()> {
        let text = value.to_string();
        self.out.extend_from_slice(text.as_bytes());
        Ok(())
    }

    fn serialize_u8(self, value: u8) -> Result<()> {
        push_u64(self.out, u64::from(value));
        Ok(())
    }

    fn serialize_u16(self, value: u16) -> Result<()> {
        push_u64(self.out, u64::from(value));
        Ok(())
    }

    fn serialize_u32(self, value: u32) -> Result<()> {
        push_u64(self.out, u64::from(value));
        Ok(())
    }

    fn serialize_u64(self, value: u64) -> Result<()> {
        push_u64(self.out, value);
        Ok(())
    }

    fn serialize_u128(self, value: u128) -> Result<()> {
        let text = value.to_string();
        self.out.extend_from_slice(text.as_bytes());
        Ok(())
    }

    fn serialize_f32(self, value: f32) -> Result<()> {
        Err(ser::Error::custom(format!(
            "float map key not supported: {value}"
        )))
    }

    fn serialize_f64(self, value: f64) -> Result<()> {
        Err(ser::Error::custom(format!(
            "float map key not supported: {value}"
        )))
    }

    fn serialize_char(self, value: char) -> Result<()> {
        let mut buffer = [0u8; 4];
        self.out
            .extend_from_slice(value.encode_utf8(&mut buffer).as_bytes());
        Ok(())
    }

    fn serialize_str(self, value: &str) -> Result<()> {
        self.out.extend_from_slice(value.as_bytes());
        Ok(())
    }

    fn serialize_bytes(self, _value: &[u8]) -> Result<()> {
        Err(ser::Error::custom("bytes map key not supported"))
    }

    fn serialize_none(self) -> Result<()> {
        Err(ser::Error::custom("null map key not supported"))
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<()> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<()> {
        Err(ser::Error::custom("unit map key not supported"))
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<()> {
        Err(ser::Error::custom("unit struct map key not supported"))
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<()> {
        self.out.extend_from_slice(variant.as_bytes());
        Ok(())
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<()> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<()> {
        Err(ser::Error::custom("newtype variant map key not supported"))
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq> {
        Err(ser::Error::custom("sequence map key not supported"))
    }

    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple> {
        Err(ser::Error::custom("tuple map key not supported"))
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct> {
        Err(ser::Error::custom("tuple struct map key not supported"))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant> {
        Err(ser::Error::custom("tuple variant map key not supported"))
    }

    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap> {
        Err(ser::Error::custom("map map key not supported"))
    }

    fn serialize_struct(self, _name: &'static str, _len: usize) -> Result<Self::SerializeStruct> {
        Err(ser::Error::custom("struct map key not supported"))
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant> {
        Err(ser::Error::custom("struct variant map key not supported"))
    }
}

impl<'a> Serializer for CanonicalSerializer<'a> {
    type Ok = ();
    type Error = CanonicalError;
    type SerializeSeq = SeqSer<'a>;
    type SerializeTuple = SeqSer<'a>;
    type SerializeTupleStruct = SeqSer<'a>;
    type SerializeTupleVariant = TupleVariantSer<'a>;
    type SerializeMap = MapSer<'a>;
    type SerializeStruct = StructSer<'a>;
    type SerializeStructVariant = StructVariantSer<'a>;

    fn serialize_bool(self, value: bool) -> Result<()> {
        self.out
            .extend_from_slice(if value { b"true" } else { b"false" });
        Ok(())
    }

    fn serialize_i8(self, value: i8) -> Result<()> {
        push_i64(self.out, i64::from(value));
        Ok(())
    }

    fn serialize_i16(self, value: i16) -> Result<()> {
        push_i64(self.out, i64::from(value));
        Ok(())
    }

    fn serialize_i32(self, value: i32) -> Result<()> {
        push_i64(self.out, i64::from(value));
        Ok(())
    }

    fn serialize_i64(self, value: i64) -> Result<()> {
        push_i64(self.out, value);
        Ok(())
    }

    fn serialize_i128(self, value: i128) -> Result<()> {
        serde_json::to_writer(self.out, &value).map_err(|err| CanonicalError(err.to_string()))
    }

    fn serialize_u8(self, value: u8) -> Result<()> {
        push_u64(self.out, u64::from(value));
        Ok(())
    }

    fn serialize_u16(self, value: u16) -> Result<()> {
        push_u64(self.out, u64::from(value));
        Ok(())
    }

    fn serialize_u32(self, value: u32) -> Result<()> {
        push_u64(self.out, u64::from(value));
        Ok(())
    }

    fn serialize_u64(self, value: u64) -> Result<()> {
        push_u64(self.out, value);
        Ok(())
    }

    fn serialize_u128(self, value: u128) -> Result<()> {
        serde_json::to_writer(self.out, &value).map_err(|err| CanonicalError(err.to_string()))
    }

    fn serialize_f32(self, value: f32) -> Result<()> {
        push_f32(self.out, value)
    }

    fn serialize_f64(self, value: f64) -> Result<()> {
        push_f64(self.out, value)
    }

    fn serialize_char(self, value: char) -> Result<()> {
        let mut buffer = [0u8; 4];
        push_escaped_str(self.out, value.encode_utf8(&mut buffer));
        Ok(())
    }

    fn serialize_str(self, value: &str) -> Result<()> {
        push_escaped_str(self.out, value);
        Ok(())
    }

    fn serialize_bytes(self, value: &[u8]) -> Result<()> {
        self.out.push(b'[');
        for (index, &byte) in value.iter().enumerate() {
            if index > 0 {
                self.out.push(b',');
            }
            push_u64(self.out, u64::from(byte));
        }
        self.out.push(b']');
        Ok(())
    }

    fn serialize_none(self) -> Result<()> {
        self.out.extend_from_slice(b"null");
        Ok(())
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<()> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<()> {
        self.out.extend_from_slice(b"null");
        Ok(())
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<()> {
        self.out.extend_from_slice(b"null");
        Ok(())
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<()> {
        push_escaped_str(self.out, variant);
        Ok(())
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<()> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<()> {
        let out = &mut *self.out;
        out.push(b'{');
        push_escaped_str(out, variant);
        out.push(b':');
        let serializer = CanonicalSerializer::child(out, self.pool);
        value.serialize(serializer)?;
        out.push(b'}');
        Ok(())
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq> {
        SeqSer::start(self.out);
        Ok(SeqSer {
            out: self.out,
            pool: self.pool,
            first: true,
            close: b"]",
        })
    }

    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple> {
        SeqSer::start(self.out);
        Ok(SeqSer {
            out: self.out,
            pool: self.pool,
            first: true,
            close: b"]",
        })
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct> {
        SeqSer::start(self.out);
        Ok(SeqSer {
            out: self.out,
            pool: self.pool,
            first: true,
            close: b"]",
        })
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant> {
        self.out.push(b'{');
        push_escaped_str(self.out, variant);
        self.out.extend_from_slice(b":[");
        Ok(TupleVariantSer {
            seq: SeqSer {
                out: self.out,
                pool: self.pool,
                first: true,
                close: b"]",
            },
        })
    }

    fn serialize_map(self, len: Option<usize>) -> Result<Self::SerializeMap> {
        let capacity = len.unwrap_or(0).min(4096);
        let map_start = self.out.len();
        self.out.push(b'{');
        Ok(MapSer {
            out: self.out,
            pool: self.pool,
            keys: self.pool.take_buffer(capacity * 8),
            records: self.pool.take_map_records(capacity),
            current_key: None,
            sorted: true,
            map_start,
        })
    }

    fn serialize_struct(self, _name: &'static str, len: usize) -> Result<Self::SerializeStruct> {
        Ok(StructSer {
            out: self.out,
            pool: self.pool,
            skip_fields: self.pending_struct_skip,
            values: self.pool.take_buffer(len.min(64) * 16),
            records: self.pool.take_field_records(len),
        })
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant> {
        Ok(StructVariantSer {
            variant,
            inner: StructSer {
                out: self.out,
                pool: self.pool,
                skip_fields: &[],
                values: self.pool.take_buffer(len.min(64) * 16),
                records: self.pool.take_field_records(len),
            },
        })
    }
}

/// Encodes a serializable value in sorted-key canonical JSON.
///
/// Matches `serde_json::to_vec(&serde_json::to_value(value))` for world-shaped
/// values (no `f32` values or float map keys). `f32` values are formatted
/// directly as `f32` rather than widened through `f64` like
/// `serde_json::to_value`, and non-string map key kinds unsupported by the
/// canonical key serializer (including floats) return an error. Intended for
/// tests/parity checks.
///
/// # Errors
///
/// Returns a canonical serialization error when the value cannot be encoded.
pub fn canonical_json<T: ?Sized + Serialize>(value: &T) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let pool = ScratchPool::new();
    let serializer = CanonicalSerializer::new(&mut bytes, &pool, &[]);
    value.serialize(serializer)?;
    Ok(bytes)
}

/// Encodes a serializable value in sorted-key canonical JSON into `out`,
/// omitting top-level struct fields listed in `skip_fields`.
///
/// # Errors
///
/// Returns a canonical serialization error when the value cannot be encoded.
pub fn encode_serializable_with_skip<T: ?Sized + Serialize>(
    value: &T,
    skip_fields: &'static [&'static str],
    out: &mut Vec<u8>,
    pool: &ScratchPool,
) -> Result<()> {
    let serializer = CanonicalSerializer::new(out, pool, skip_fields);
    value.serialize(serializer)
}

#[cfg(test)]
mod tests {
    use serde::Serialize;
    use serde::ser::{SerializeMap, Serializer};

    use super::{
        CanonicalError, ScratchPool, canonical_json, encode_serializable_with_skip,
        escaped_json_str_len, push_escaped_str,
    };

    struct FloatKeyMap;

    impl Serialize for FloatKeyMap {
        fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            let mut map = serializer.serialize_map(Some(1))?;
            map.serialize_entry(&0.5_f32, &1_u32)?;
            map.end()
        }
    }

    struct UnsortedMap;

    impl Serialize for UnsortedMap {
        fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            let mut map = serializer.serialize_map(Some(3))?;
            map.serialize_entry("z", &3_u32)?;
            map.serialize_entry("a", &1_u32)?;
            map.serialize_entry("m", &vec![true, false])?;
            map.end()
        }
    }

    struct NestedUnsortedMap;

    impl Serialize for NestedUnsortedMap {
        fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            let mut map = serializer.serialize_map(Some(2))?;
            map.serialize_entry("outer", &UnsortedMap)?;
            map.serialize_entry("before", &7_u32)?;
            map.end()
        }
    }

    #[derive(Serialize)]
    struct SkippedStruct {
        zed: u32,
        skip_me: u32,
        alpha: &'static str,
    }

    #[test]
    fn canonical_json_matches_value_shape_but_formats_f32_directly() {
        let value = serde_json::json!({"z": [1, true, null], "a": {"b": "x"}});
        assert_eq!(
            canonical_json(&value).expect("canonical value"),
            serde_json::to_vec(&value).expect("value json")
        );
        let direct = canonical_json(&0.1_f32).expect("direct f32");
        assert_eq!(
            direct,
            serde_json::to_vec(&0.1_f32).expect("serde f32 json")
        );
        let via_value = serde_json::to_vec(&serde_json::to_value(0.1_f32).expect("value f32"))
            .expect("value f32 json");
        assert_ne!(
            direct, via_value,
            "f32 is formatted directly rather than widened through Value"
        );
        let err = canonical_json(&FloatKeyMap).expect_err("float map keys rejected");
        assert_eq!(err.to_string(), "float map key not supported: 0.5");
    }

    #[test]
    fn canonical_json_escapes_numbers_floats_and_unsorted_maps_exactly() {
        let mut control_chars = String::new();
        for byte in 0_u8..0x20 {
            control_chars.push(char::from(byte));
        }
        let tricky = format!("abcdefgh\"i\\j{control_chars}klmnop\t\r\n\u{007f}é😀");
        let value = serde_json::json!({
            "a": tricky,
            "b": "0123456789abcdefghijklmnopqrstuvwxyz",
            "c": [0, -1, 1, 9, 10, 99, 100, 1_234_567_890],
            "d": {"z": false, "a": null},
        });
        assert_eq!(
            canonical_json(&value).expect("canonical strings"),
            serde_json::to_vec(&value).expect("serde strings")
        );
        for offset in 0..16 {
            for special in ['"', '\\', '\n', '\u{0001}'] {
                let mut text = "a".repeat(offset);
                text.push(special);
                text.push_str(&"b".repeat(17 - offset));
                assert_eq!(
                    canonical_json(&text).expect("canonical special string"),
                    serde_json::to_vec(&text).expect("serde special string"),
                    "special {special:?} at offset {offset}"
                );
            }
        }

        let numbers = (
            i64::MIN,
            i64::MAX,
            -1_i64,
            0_i64,
            1_i64,
            9_i64,
            10_i64,
            99_i64,
            100_i64,
            u64::MAX,
            i128::from(i64::MIN),
            u128::from(u64::MAX),
        );
        assert_eq!(
            canonical_json(&numbers).expect("canonical ints"),
            serde_json::to_vec(&numbers).expect("serde ints")
        );
        let floats = (
            -0.0_f64, 0.0_f64, 1.0_f64, 0.1_f64, 1e300_f64, 0.1_f32, -0.0_f32, 1.5_f32,
        );
        assert_eq!(
            canonical_json(&floats).expect("canonical floats"),
            serde_json::to_vec(&floats).expect("serde floats")
        );
        assert_eq!(
            canonical_json(&UnsortedMap).expect("canonical unsorted map"),
            br#"{"a":1,"m":[true,false],"z":3}"#
        );
        assert_eq!(
            canonical_json(&NestedUnsortedMap).expect("nested unsorted map"),
            br#"{"before":7,"outer":{"a":1,"m":[true,false],"z":3}}"#
        );
    }

    #[test]
    fn encode_serializable_with_skip_sorts_keys_and_omits_fields() {
        let pool = ScratchPool::new();
        let mut bytes = Vec::new();
        encode_serializable_with_skip(
            &SkippedStruct {
                zed: 2,
                skip_me: 9,
                alpha: "a",
            },
            &["skip_me"],
            &mut bytes,
            &pool,
        )
        .expect("skipped struct");
        assert_eq!(bytes, br#"{"alpha":"a","zed":2}"#);
    }

    #[test]
    fn canonical_helpers_match_string_escaping_length() {
        let text = "a\"b\\c\n\u{0001}";
        let mut bytes = Vec::new();
        push_escaped_str(&mut bytes, text);
        assert_eq!(bytes.len(), escaped_json_str_len(text.as_bytes()));
        assert_eq!(
            bytes,
            serde_json::to_vec(text).expect("serde escaped string")
        );
    }

    #[test]
    fn scratch_pool_reused_buffers_reserve_requested_capacity() {
        let pool = ScratchPool::new();
        let buffer = pool.take_buffer(16);
        assert!(buffer.capacity() >= 16);
        pool.return_buffer(buffer);
        let buffer = pool.take_buffer(100);
        assert_eq!(buffer.len(), 0);
        assert!(
            buffer.capacity() >= 100,
            "buffer capacity {} < requested 100",
            buffer.capacity()
        );
        pool.return_buffer(buffer);

        let records = pool.take_field_records(1);
        pool.return_field_records(records);
        let records = pool.take_field_records(100);
        assert!(records.capacity() >= 100);
        pool.return_field_records(records);

        let records = pool.take_map_records(1);
        pool.return_map_records(records);
        let records = pool.take_map_records(100);
        assert!(records.capacity() >= 100);
        pool.return_map_records(records);
    }

    #[test]
    fn canonical_error_display_and_equality_are_stable() {
        let error = CanonicalError("boom".to_string());
        assert_eq!(error.to_string(), "boom");
        assert_eq!(error.clone(), error);
    }
}
