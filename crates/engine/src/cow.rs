//! Copy-on-write slot used for top-level [`crate::world::World`] partitions.
//!
//! Cloning a `World` increments reference counts for every slot instead of
//! deep-copying its state; only a partition mutated through `DerefMut` is
//! copied (`Arc::make_mut`) the first time it is touched. This keeps trial
//! clones for transactional commits proportional to the changed partitions
//! rather than the whole world.

use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::de::Deserialize;
use serde::ser::Serialize;
use serde::{Deserializer, Serializer};

static COW_CLONE_COUNT: AtomicU64 = AtomicU64::new(0);
static COW_SERIALIZE_COUNT: AtomicU64 = AtomicU64::new(0);

/// Process-wide count of `CowSlot` clones (a full `World` clone clones every
/// top-level slot; read projections must not increment this).
#[must_use]
pub fn clone_count() -> u64 {
    COW_CLONE_COUNT.load(Ordering::Relaxed)
}

/// Process-wide count of `CowSlot` serializations (full-world serialization
/// increments this once per top-level slot; read projections must not).
#[must_use]
pub fn serialize_count() -> u64 {
    COW_SERIALIZE_COUNT.load(Ordering::Relaxed)
}

/// Cheaply cloneable, lazily copied world partition.
pub struct CowSlot<T> {
    inner: Arc<T>,
    generation: u64,
}

impl<T> CowSlot<T> {
    /// Wraps `value` in a fresh copy-on-write slot.
    #[must_use]
    pub fn new(value: T) -> Self {
        Self {
            inner: Arc::new(value),
            generation: 0,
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
    /// Mutable reference, deep-copying the value when other clones exist.
    pub fn make_mut(&mut self) -> &mut T {
        self.generation = self.generation.wrapping_add(1);
        Arc::make_mut(&mut self.inner)
    }

    /// Replaces the stored value and returns the previous one.
    pub fn replace(&mut self, value: T) -> T {
        self.generation = self.generation.wrapping_add(1);
        let previous = std::mem::replace(&mut self.inner, Arc::new(value));
        Arc::try_unwrap(previous).unwrap_or_else(|shared| (*shared).clone())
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
        COW_CLONE_COUNT.fetch_add(1, Ordering::Relaxed);
        Self {
            inner: Arc::clone(&self.inner),
            generation: self.generation,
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
        Arc::make_mut(&mut self.inner)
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
        COW_SERIALIZE_COUNT.fetch_add(1, Ordering::Relaxed);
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
