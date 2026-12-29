//! Fast canonical JSON encoding for world snapshots.
//!
//! Produces canonical JSON bytes (sorted object keys, compact formatting)
//! byte-identical to `serde_json::to_vec(&world.to_snapshot_value())` for
//! [`World`] snapshots without building an intermediate [`serde_json::Value`]
//! tree. Snapshot top-level/nested filter rules matching
//! `engine::World::to_snapshot_value` are applied during encoding.
//!
//! The same serializer backs [`canonical_json`] for world-shaped values.
//! Unlike `serde_json::to_value`, it formats `f32` values directly as `f32`
//! (not widened through `f64`) and rejects float map keys and other map-key
//! kinds unsupported by its key serializer; world snapshots contain none of
//! those.

use std::cell::RefCell;
use std::fmt;

use engine::world::World;
use serde::ser::{
    self, Serialize, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant,
    SerializeTuple, SerializeTupleStruct, SerializeTupleVariant, Serializer,
};

/// Canonical JSON encoding error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanonicalError(String);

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

const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;

/// Reusable scratch allocations across nested canonical containers.
///
/// `RefCell` lets recursive serializers borrow a scratch buffer only for the
/// non-recursive take/return operations while sharing an immutable pool
/// reference through all compound serializer lifetimes.
struct ScratchPool {
    inner: RefCell<ScratchPoolInner>,
}

#[derive(Default)]
struct ScratchPoolInner {
    buffers: Vec<Vec<u8>>,
    field_records: Vec<Vec<FieldRecord>>,
    map_records: Vec<Vec<MapRecord>>,
}

impl ScratchPool {
    fn new() -> Self {
        Self {
            inner: RefCell::new(ScratchPoolInner::default()),
        }
    }

    fn take_buffer(&self, capacity: usize) -> Vec<u8> {
        let mut inner = self.inner.borrow_mut();
        if let Some(mut buffer) = inner.buffers.pop() {
            buffer.clear();
            if buffer.capacity() < capacity {
                buffer.reserve(capacity - buffer.capacity());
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
                records.reserve(capacity - records.capacity());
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
                records.reserve(capacity - records.capacity());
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

fn hash_update(hash: &mut u64, bytes: &[u8]) {
    let mut state = *hash;
    for &byte in bytes {
        state ^= u64::from(byte);
        state = state.wrapping_mul(FNV_PRIME);
    }
    *hash = state;
}

fn push_u64(out: &mut Vec<u8>, value: u64) {
    let mut buf = [0u8; 20];
    let mut index = buf.len();
    let mut value = value;
    loop {
        index -= 1;
        buf[index] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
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

fn push_escaped_str(out: &mut Vec<u8>, value: &str) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push(b'"');
    let bytes = value.as_bytes();
    let mut start = 0usize;
    for (index, &byte) in bytes.iter().enumerate() {
        let escape = ESCAPE_LOOKUP[byte as usize];
        if escape == 0 {
            continue;
        }
        if index > start {
            out.extend_from_slice(&bytes[start..index]);
        }
        match escape {
            b'u' => {
                out.extend_from_slice(b"\\u00");
                out.push(HEX[(byte >> 4) as usize]);
                out.push(HEX[(byte & 0x0F) as usize]);
            }
            other => {
                out.push(b'\\');
                out.push(other);
            }
        }
        start = index + 1;
    }
    if start < bytes.len() {
        out.extend_from_slice(&bytes[start..]);
    }
    out.push(b'"');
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
    filter_leagues_narratives: bool,
    is_root: bool,
    root_hash: Option<&'a mut u64>,
}

impl<'a> CanonicalSerializer<'a> {
    fn new(
        out: &'a mut Vec<u8>,
        pool: &'a ScratchPool,
        pending_struct_skip: &'static [&'static str],
        filter_leagues_narratives: bool,
        is_root: bool,
        root_hash: Option<&'a mut u64>,
    ) -> Self {
        Self {
            out,
            pool,
            pending_struct_skip,
            filter_leagues_narratives,
            is_root,
            root_hash,
        }
    }

    fn child<'b>(
        out: &'b mut Vec<u8>,
        pool: &'b ScratchPool,
        filter_leagues_narratives: bool,
        pending_struct_skip: &'static [&'static str],
    ) -> CanonicalSerializer<'b> {
        CanonicalSerializer::new(
            out,
            pool,
            pending_struct_skip,
            filter_leagues_narratives,
            false,
            None,
        )
    }
}

#[derive(Debug)]
struct FieldRecord {
    key: &'static str,
    start: usize,
    end: usize,
}

fn final_push(out: &mut Vec<u8>, hash: &mut Option<&mut u64>, byte: u8) {
    if let Some(state) = hash.as_deref_mut() {
        hash_update(state, &[byte]);
    }
    out.push(byte);
}

fn final_extend(out: &mut Vec<u8>, hash: &mut Option<&mut u64>, bytes: &[u8]) {
    if let Some(state) = hash.as_deref_mut() {
        hash_update(state, bytes);
    }
    out.extend_from_slice(bytes);
}

struct StructSer<'a> {
    out: &'a mut Vec<u8>,
    pool: &'a ScratchPool,
    root_hash: Option<&'a mut u64>,
    skip_fields: &'static [&'static str],
    filter_leagues_narratives: bool,
    is_root: bool,
    values: Vec<u8>,
    records: Vec<FieldRecord>,
}

impl StructSer<'_> {
    fn finish(self) {
        let StructSer {
            out,
            pool,
            mut root_hash,
            values,
            mut records,
            ..
        } = self;
        records.sort_by(|left, right| left.key.cmp(right.key));
        if root_hash.is_some() {
            let mut key_buffer = Vec::new();
            final_push(out, &mut root_hash, b'{');
            for (index, record) in records.iter().enumerate() {
                if index > 0 {
                    final_push(out, &mut root_hash, b',');
                }
                key_buffer.clear();
                push_escaped_str(&mut key_buffer, record.key);
                final_extend(out, &mut root_hash, &key_buffer);
                final_push(out, &mut root_hash, b':');
                final_extend(out, &mut root_hash, &values[record.start..record.end]);
            }
            final_push(out, &mut root_hash, b'}');
        } else {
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
        }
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
        if self.skip_fields.contains(&key) {
            return Ok(());
        }
        let start = self.values.len();
        let child_skip = if self.is_root && self.filter_leagues_narratives && key == "leagues" {
            &["narratives"] as &'static [&'static str]
        } else {
            &[]
        };
        let serializer = CanonicalSerializer::child(
            &mut self.values,
            self.pool,
            self.filter_leagues_narratives,
            child_skip,
        );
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
        records.sort_by(|left, right| left.key.cmp(right.key));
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
    start: usize,
    end: usize,
}

struct MapSer<'a> {
    out: &'a mut Vec<u8>,
    pool: &'a ScratchPool,
    values: Vec<u8>,
    keys: Vec<u8>,
    records: Vec<MapRecord>,
    current_key: Option<(usize, usize)>,
    sorted: bool,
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
        let start = self.values.len();
        let serializer = CanonicalSerializer::child(&mut self.values, self.pool, false, &[]);
        value.serialize(serializer)?;
        let end = self.values.len();
        if let Some(previous) = self.records.last()
            && self.keys[previous.key_start..previous.key_end] > self.keys[key_start..key_end]
        {
            self.sorted = false;
        }
        self.records.push(MapRecord {
            key_start,
            key_end,
            start,
            end,
        });
        Ok(())
    }

    fn end(self) -> Result<()> {
        let MapSer {
            out,
            pool,
            values,
            keys,
            mut records,
            sorted,
            ..
        } = self;
        if !sorted {
            records.sort_by(|left, right| {
                keys[left.key_start..left.key_end].cmp(&keys[right.key_start..right.key_end])
            });
        }
        out.push(b'{');
        for (index, record) in records.iter().enumerate() {
            if index > 0 {
                out.push(b',');
            }
            let key = std::str::from_utf8(&keys[record.key_start..record.key_end])
                .map_err(|err| CanonicalError(err.to_string()))?;
            push_escaped_str(out, key);
            out.push(b':');
            out.extend_from_slice(&values[record.start..record.end]);
        }
        out.push(b'}');
        pool.return_buffer(keys);
        pool.return_buffer(values);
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
        let serializer = CanonicalSerializer::child(&mut *self.out, self.pool, false, &[]);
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
        let serializer = CanonicalSerializer::child(out, self.pool, false, &[]);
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
        Ok(MapSer {
            out: self.out,
            pool: self.pool,
            values: self.pool.take_buffer(capacity.min(1024) * 16),
            keys: self.pool.take_buffer(capacity * 8),
            records: self.pool.take_map_records(capacity),
            current_key: None,
            sorted: true,
        })
    }

    fn serialize_struct(self, _name: &'static str, len: usize) -> Result<Self::SerializeStruct> {
        Ok(StructSer {
            out: self.out,
            pool: self.pool,
            root_hash: self.root_hash,
            skip_fields: self.pending_struct_skip,
            filter_leagues_narratives: self.filter_leagues_narratives,
            is_root: self.is_root,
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
                root_hash: None,
                skip_fields: &[],
                filter_leagues_narratives: false,
                is_root: false,
                values: self.pool.take_buffer(len.min(64) * 16),
                records: self.pool.take_field_records(len),
            },
        })
    }
}

/// Encodes `world` into canonical snapshot JSON bytes + fingerprint without
/// constructing an intermediate [`serde_json::Value`].
///
/// # Errors
///
/// Returns a canonical serialization error when the world cannot be encoded.
fn encode_world_canonical_bytes(world: &World, compute_hash: bool) -> Result<(Vec<u8>, u64)> {
    let skip_fields: &'static [&'static str] =
        match (world.realism_enabled(), world.market_events_enabled()) {
            (true, true) => &[],
            (false, true) => &["realism"],
            (true, false) => &["market_events"],
            (false, false) => &["realism", "market_events"],
        };
    let mut bytes = Vec::with_capacity(4 * 1024 * 1024);
    let mut fingerprint = FNV_OFFSET;
    let pool = ScratchPool::new();
    let filter_leagues_narratives = !world.narratives_enabled();
    let root_hash = compute_hash.then_some(&mut fingerprint);
    let serializer = CanonicalSerializer::new(
        &mut bytes,
        &pool,
        skip_fields,
        filter_leagues_narratives,
        true,
        root_hash,
    );
    world.serialize(serializer)?;
    if !compute_hash {
        fingerprint = 0;
    }
    Ok((bytes, fingerprint))
}

/// Encodes `world` into canonical snapshot JSON bytes without computing the
/// FNV fingerprint (which can run concurrently with compression).
///
/// # Errors
///
/// Returns a canonical serialization error when the world cannot be encoded.
pub fn canonical_world_bytes(world: &World) -> Result<Vec<u8>> {
    encode_world_canonical_bytes(world, false).map(|(bytes, _)| bytes)
}

/// Encodes `world` into canonical snapshot JSON bytes and fingerprint.
///
/// # Errors
///
/// Returns a canonical serialization error when the world cannot be encoded.
pub fn canonical_world_snapshot(world: &World) -> Result<CanonicalJson> {
    let (bytes, fingerprint) = encode_world_canonical_bytes(world, true)?;
    Ok(CanonicalJson { bytes, fingerprint })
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
    let serializer = CanonicalSerializer::new(&mut bytes, &pool, &[], false, false, None);
    value.serialize(serializer)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use domain::catalog::parse_catalog;
    use domain::content::{CONTENT_FILES, parse_content};
    use engine::world::initialize_new_world;
    use serde::Serialize;
    use serde::ser::{SerializeMap, Serializer};

    use super::{canonical_json, canonical_world_snapshot};
    use crate::StoredWorld;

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

    fn curated_world() -> engine::world::World {
        let data_dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
        let catalog_text =
            std::fs::read_to_string(data_dir.join("catalog.json")).expect("read curated catalog");
        let catalog = parse_catalog(&catalog_text).expect("catalog parses");
        let documents = CONTENT_FILES
            .into_iter()
            .map(|stem| {
                let path = data_dir.join("content").join(format!("{stem}.json"));
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
                (stem.to_string(), text)
            })
            .collect::<BTreeMap<_, _>>();
        let content = parse_content(&documents).expect("content parses");
        initialize_new_world(&catalog, &content, &content.config, 730, 1_000).expect("world")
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
        assert!(
            canonical_json(&FloatKeyMap).is_err(),
            "float map keys are rejected by the canonical serializer"
        );
    }

    #[test]
    fn canonical_world_matches_value_encoding_and_stored_snapshot_for_filters() {
        let base = curated_world();
        for realism_enabled in [false, true] {
            for market_events_enabled in [false, true] {
                for narratives_enabled in [false, true] {
                    let mut world = base.clone();
                    // Make conditional fields non-empty so the filters actually
                    // exercise removal/presence in both encoders.
                    world.realism.sponsorships.next_contract_serial = 1;
                    world.market_events.next_serial = 1;
                    world.leagues.narratives.initialized = true;
                    world.rules.simulation.realism.enabled = realism_enabled;
                    world.rules.simulation.market_events.enabled = market_events_enabled;
                    world.rules.simulation.narratives_enabled = narratives_enabled;

                    let canonical = canonical_world_snapshot(&world).expect("canonical");
                    let value = world.to_snapshot_value().expect("snapshot value");
                    let value_bytes = serde_json::to_vec(&value).expect("value bytes");
                    assert_eq!(
                        canonical.bytes, value_bytes,
                        "filter mismatch realism={realism_enabled} market_events={market_events_enabled} narratives={narratives_enabled}"
                    );
                    assert_eq!(
                        canonical_json(&value).expect("canonical value"),
                        value_bytes
                    );
                    let fast = StoredWorld::from_world(&world, 1_000).expect("fast stored");
                    let legacy = StoredWorld::from_world_value(value, 1_000).expect("legacy");
                    assert_eq!(fast.state, legacy.state);
                    assert_eq!(fast.fingerprint, legacy.fingerprint);
                    assert_eq!(fast.uncompressed_bytes, legacy.uncompressed_bytes);
                    assert_eq!(fast.stored_bytes(), legacy.stored_bytes());
                }
            }
        }
    }
}
