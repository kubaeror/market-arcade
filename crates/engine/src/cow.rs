//! Copy-on-write slot used for top-level [`crate::world::World`] partitions.
//!
//! Cloning a `World` increments reference counts for every slot instead of
//! deep-copying its state; only a partition mutated through `DerefMut` is
//! copied (`Arc::make_mut`) the first time it is touched. This keeps trial
//! clones for transactional commits proportional to the changed partitions
//! rather than the whole world.

use std::cell::Cell;
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::de::Deserialize;
use serde::ser::Serialize;
use serde::{Deserializer, Serializer};

thread_local! {
    /// Per-thread count of `CowSlot` clones (isolated across parallel tests
    /// and tasks; a full `World` clone clones every top-level slot while read
    /// projections must not increment this on the reading thread).
    static COW_CLONE_COUNT: Cell<u64> = const { Cell::new(0) };
    /// Per-thread count of `CowSlot` serializations (full-world serialization
    /// increments this once per top-level slot; read projections must not).
    static COW_SERIALIZE_COUNT: Cell<u64> = const { Cell::new(0) };
}
static NEXT_COW_LINEAGE: AtomicU64 = AtomicU64::new(1);
static COW_PARTITION_COPY_BYTES: AtomicU64 = AtomicU64::new(0);

/// Current-thread count of `CowSlot` clones (a full `World` clone clones every
/// top-level slot; read projections must not increment this).
#[must_use]
pub fn clone_count() -> u64 {
    COW_CLONE_COUNT.with(Cell::get)
}

/// Current-thread count of `CowSlot` serializations (full-world serialization
/// increments this once per top-level slot; read projections must not).
#[must_use]
pub fn serialize_count() -> u64 {
    COW_SERIALIZE_COUNT.with(Cell::get)
}

/// Process-wide measured inline storage bytes copied by `Arc::make_mut`
/// copy-on-write partition clones (`size_of::<T>()` per actual clone; excludes
/// separately heap-allocated nested buffers).
#[must_use]
pub fn partition_copy_bytes() -> u64 {
    COW_PARTITION_COPY_BYTES.load(Ordering::Relaxed)
}

/// Identity of a copy-on-write slot used for change detection.
///
/// `lineage` is globally unique and never reused, so wholesale slot
/// replacement (`.into()` / `From<T>`) is detected even when the new slot's
/// mutation generation starts at zero or the allocator reuses an address.
/// `generation` detects in-place mutation of the same slot; `ptr_id` is
/// included defensively.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CowSlotIdentity {
    /// Globally unique non-reused slot lineage identifier.
    pub lineage: u64,
    /// Mutation generation of this slot lineage.
    pub generation: u64,
    /// Backing allocation address (diagnostic/defensive; never used alone).
    pub ptr_id: usize,
}

/// Cheaply cloneable, lazily copied world partition.
pub struct CowSlot<T> {
    inner: Arc<T>,
    generation: u64,
    lineage: u64,
}

impl<T> CowSlot<T> {
    /// Wraps `value` in a fresh copy-on-write slot with a new unique lineage.
    #[must_use]
    pub fn new(value: T) -> Self {
        Self {
            inner: Arc::new(value),
            generation: 0,
            lineage: NEXT_COW_LINEAGE.fetch_add(1, Ordering::Relaxed),
        }
    }

    /// Monotonic mutation generation for this slot. Clones share the same
    /// generation until either side takes a mutable borrow or replaces its
    /// value, which makes change detection reliable even when a unique `Arc`
    /// is mutated in place.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Globally unique non-reused lineage identifier of this slot allocation.
    #[must_use]
    pub fn lineage(&self) -> u64 {
        self.lineage
    }

    /// Complete change-detection identity (lineage + generation + address).
    #[must_use]
    pub fn identity(&self) -> CowSlotIdentity {
        CowSlotIdentity {
            lineage: self.lineage,
            generation: self.generation,
            ptr_id: self.ptr_id(),
        }
    }

    /// Process-local identity of the backing allocation.
    #[must_use]
    pub fn ptr_id(&self) -> usize {
        Arc::as_ptr(&self.inner) as usize
    }

    /// Whether two slots share the same backing allocation.
    #[must_use]
    pub fn shares_storage(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

impl<T: Clone> CowSlot<T> {
    fn ensure_unique(&mut self) {
        if Arc::strong_count(&self.inner) != 1 {
            let bytes = u64::try_from(std::mem::size_of::<T>()).unwrap_or(u64::MAX);
            COW_PARTITION_COPY_BYTES.fetch_add(bytes, Ordering::Relaxed);
            let cloned = (*self.inner).clone();
            self.inner = Arc::new(cloned);
        }
    }

    /// Mutable reference, deep-copying the value when other clones exist.
    ///
    /// # Panics
    ///
    /// Panics only if the internal uniqueness invariant is violated
    /// (`Arc::get_mut` fails after `ensure_unique`).
    pub fn make_mut(&mut self) -> &mut T {
        self.generation = self.generation.wrapping_add(1);
        self.ensure_unique();
        Arc::get_mut(&mut self.inner).expect("CowSlot is unique after copy-on-write")
    }

    /// Replaces the stored value in this slot lineage (old value dropped).
    pub fn replace(&mut self, value: T) {
        self.generation = self.generation.wrapping_add(1);
        self.inner = Arc::new(value);
    }
}

impl<T> From<T> for CowSlot<T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl<T: Default> Default for CowSlot<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T: Clone> Clone for CowSlot<T> {
    fn clone(&self) -> Self {
        COW_CLONE_COUNT.with(|count| count.set(count.get().saturating_add(1)));
        Self {
            inner: Arc::clone(&self.inner),
            generation: self.generation,
            lineage: self.lineage,
        }
    }
}

impl<T: fmt::Debug> fmt::Debug for CowSlot<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (**self).fmt(f)
    }
}

impl<T: PartialEq> PartialEq for CowSlot<T> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl<T: Eq> Eq for CowSlot<T> {}

impl<T: PartialEq> PartialEq<T> for CowSlot<T> {
    fn eq(&self, other: &T) -> bool {
        &**self == other
    }
}

impl<T: PartialEq> PartialEq<&T> for CowSlot<T> {
    fn eq(&self, other: &&T) -> bool {
        &**self == *other
    }
}

impl<T> Deref for CowSlot<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl<T: Clone> DerefMut for CowSlot<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.generation = self.generation.wrapping_add(1);
        self.ensure_unique();
        Arc::get_mut(&mut self.inner).expect("CowSlot is unique after copy-on-write")
    }
}

#[allow(clippy::into_iter_without_iter)]
impl<'a, T> IntoIterator for &'a CowSlot<T>
where
    &'a T: IntoIterator,
{
    type Item = <&'a T as IntoIterator>::Item;
    type IntoIter = <&'a T as IntoIterator>::IntoIter;

    fn into_iter(self) -> Self::IntoIter {
        (&**self).into_iter()
    }
}

#[allow(clippy::into_iter_without_iter)]
impl<'a, T> IntoIterator for &'a mut CowSlot<T>
where
    T: Clone,
    &'a mut T: IntoIterator,
{
    type Item = <&'a mut T as IntoIterator>::Item;
    type IntoIter = <&'a mut T as IntoIterator>::IntoIter;

    fn into_iter(self) -> Self::IntoIter {
        (&mut **self).into_iter()
    }
}

impl<T: Serialize> Serialize for CowSlot<T> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        COW_SERIALIZE_COUNT.with(|count| count.set(count.get().saturating_add(1)));
        (**self).serialize(serializer)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for CowSlot<T> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        T::deserialize(deserializer).map(Self::new)
    }
}

#[cfg(test)]
mod tests {
    use super::{CowSlot, partition_copy_bytes};

    #[test]
    fn wholesale_replacement_gets_new_unique_lineage_at_generation_zero() {
        let original = CowSlot::new(vec![1_i32]);
        assert_eq!(original.generation(), 0);
        let original_identity = original.identity();
        let replacement: CowSlot<Vec<i32>> = vec![2_i32].into();
        assert_eq!(replacement.generation(), 0);
        assert_ne!(replacement.lineage(), original.lineage());
        assert_ne!(replacement.identity(), original_identity);
        let another: CowSlot<Vec<i32>> = vec![3_i32].into();
        assert_ne!(replacement.lineage(), another.lineage());
    }

    #[test]
    fn clone_shares_identity_until_mutation_and_replace_keeps_lineage() {
        let mut original = CowSlot::new(vec![1_i32]);
        let clone = original.clone();
        assert_eq!(original.identity(), clone.identity());
        original.make_mut().push(2);
        assert_eq!(original.lineage(), clone.lineage());
        assert_ne!(original.generation(), clone.generation());
        assert_ne!(original.identity(), clone.identity());
        let lineage = original.lineage();
        original.replace(vec![9]);
        assert_eq!(original.lineage(), lineage);
        assert!(original.generation() > clone.generation());
    }

    #[test]
    fn lineages_are_never_reused_across_drop_and_allocator_reuse() {
        let first = CowSlot::new(1_u64);
        let first_lineage = first.lineage();
        let first_ptr = first.ptr_id();
        drop(first);
        let mut previous_lineage = first_lineage;
        let mut saw_same_address = false;
        for _ in 0..4_096 {
            let slot = CowSlot::new(42_u64);
            assert_ne!(slot.lineage(), first_lineage);
            assert_ne!(slot.lineage(), previous_lineage);
            if slot.ptr_id() == first_ptr {
                saw_same_address = true;
                assert_ne!(slot.lineage(), first_lineage);
                assert_ne!(slot.identity().ptr_id, 0);
            }
            previous_lineage = slot.lineage();
        }
        let _ = saw_same_address;
    }

    #[test]
    fn cow_partition_copy_bytes_counts_actual_clone_on_write() {
        let mut slot = CowSlot::new(vec![1_u64, 2, 3]);
        let shared = slot.clone();
        let before = partition_copy_bytes();
        slot.make_mut().push(4);
        let after = partition_copy_bytes();
        assert!(
            after.saturating_sub(before)
                >= u64::try_from(std::mem::size_of::<Vec<u64>>()).expect("size fits"),
            "copy-on-write clone must account inline partition bytes"
        );
        let unique_before = partition_copy_bytes();
        slot.make_mut().push(5);
        assert_eq!(
            partition_copy_bytes(),
            unique_before,
            "unique slot mutation must not count a COW copy"
        );
        assert_eq!(shared.len(), 3);
        assert_eq!(slot.len(), 5);
    }
}
