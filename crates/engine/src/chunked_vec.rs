//! Chunked copy-on-write sequence for bounded histories that are cloned with
//! the world snapshot/tick backup. Cloning shares chunks instead of copying
//! every element; appending or trimming only copies the touched chunk.

use std::fmt;
use std::ops::Index;
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

const CHUNK_SIZE: usize = 256;

/// Append-mostly sequence backed by shared fixed-size chunks.
pub struct ChunkedVec<T> {
    chunks: Vec<Arc<Vec<T>>>,
    len: usize,
}

impl<T> ChunkedVec<T> {
    /// Creates an empty sequence.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            chunks: Vec::new(),
            len: 0,
        }
    }

    /// Number of stored elements.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Whether no elements are stored.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Iterates elements from front to back.
    #[must_use]
    pub fn iter(&self) -> Iter<'_, T> {
        Iter {
            chunks: &self.chunks,
            front_chunk: 0,
            front_index: 0,
            back_chunk: self.chunks.len(),
            back_index: self.chunks.last().map_or(0, |chunk| chunk.len()),
        }
    }

    /// Last stored element.
    #[must_use]
    pub fn last(&self) -> Option<&T> {
        self.chunks.last().and_then(|chunk| chunk.last())
    }

    /// Removes all elements.
    pub fn clear(&mut self) {
        self.chunks.clear();
        self.len = 0;
    }

    fn from_vec(values: Vec<T>) -> Self {
        let mut out = Self::new();
        out.len = values.len();
        let mut iter = values.into_iter();
        loop {
            let chunk: Vec<T> = iter.by_ref().take(CHUNK_SIZE).collect();
            if chunk.is_empty() {
                break;
            }
            out.chunks.push(Arc::new(chunk));
        }
        out
    }
}

impl<T: Clone> ChunkedVec<T> {
    /// Appends one element.
    pub fn push(&mut self, value: T) {
        let needs_new_chunk = self
            .chunks
            .last()
            .is_none_or(|chunk| chunk.len() >= CHUNK_SIZE);
        if needs_new_chunk {
            self.chunks.push(Arc::new(vec![value]));
        } else if let Some(chunk) = self.chunks.last_mut() {
            Arc::make_mut(chunk).push(value);
        }
        self.len = self.len.saturating_add(1);
    }

    /// Keeps only the first `len` elements.
    pub fn truncate(&mut self, len: usize) {
        if len >= self.len {
            return;
        }
        let mut remaining = len;
        let mut chunk_count = 0usize;
        for chunk in &self.chunks {
            if remaining == 0 {
                break;
            }
            if remaining >= chunk.len() {
                remaining -= chunk.len();
                chunk_count += 1;
            } else {
                chunk_count += 1;
                break;
            }
        }
        self.chunks.truncate(chunk_count);
        if remaining > 0
            && let Some(chunk) = self.chunks.last_mut()
        {
            let inner = Arc::make_mut(chunk);
            inner.truncate(remaining);
        }
        self.len = len;
    }

    /// Removes the first `count` elements (front-drain).
    pub fn remove_front(&mut self, count: usize) {
        let count = count.min(self.len);
        if count == 0 {
            return;
        }
        let mut left = count;
        while left > 0 {
            let Some(front) = self.chunks.first() else {
                break;
            };
            if left >= front.len() {
                left -= front.len();
                self.chunks.remove(0);
            } else {
                if let Some(chunk) = self.chunks.first_mut() {
                    let inner = Arc::make_mut(chunk);
                    inner.drain(0..left);
                }
                left = 0;
            }
        }
        self.len = self.len.saturating_sub(count);
    }

    /// Retains only elements matching `predicate`, preserving order.
    pub fn retain<F>(&mut self, mut predicate: F)
    where
        F: FnMut(&T) -> bool,
    {
        let mut replacement = Self::new();
        for chunk in &self.chunks {
            let kept: Vec<T> = chunk
                .iter()
                .filter(|item| predicate(item))
                .cloned()
                .collect();
            if !kept.is_empty() {
                replacement.len = replacement.len.saturating_add(kept.len());
                replacement.chunks.push(Arc::new(kept));
            }
        }
        *self = replacement;
    }
}

impl<T> Default for ChunkedVec<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Clone for ChunkedVec<T> {
    fn clone(&self) -> Self {
        Self {
            chunks: self.chunks.clone(),
            len: self.len,
        }
    }
}

impl<T: fmt::Debug> fmt::Debug for ChunkedVec<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_list().entries(self.iter()).finish()
    }
}

impl<T: PartialEq> PartialEq for ChunkedVec<T> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.iter().eq(other.iter())
    }
}

impl<T: Eq> Eq for ChunkedVec<T> {}

impl<T> Index<usize> for ChunkedVec<T> {
    type Output = T;

    fn index(&self, index: usize) -> &Self::Output {
        assert!(index < self.len, "ChunkedVec index out of bounds");
        let mut remaining = index;
        for chunk in &self.chunks {
            if remaining < chunk.len() {
                return &chunk[remaining];
            }
            remaining -= chunk.len();
        }
        unreachable!("ChunkedVec index within len must resolve");
    }
}

impl<T: Clone> Extend<T> for ChunkedVec<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, iter: I) {
        for value in iter {
            self.push(value);
        }
    }
}

impl<T: Clone> FromIterator<T> for ChunkedVec<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        let mut out = Self::new();
        out.extend(iter);
        out
    }
}

impl<T: Clone> From<Vec<T>> for ChunkedVec<T> {
    fn from(values: Vec<T>) -> Self {
        Self::from_vec(values)
    }
}

/// Double-ended iterator over a [`ChunkedVec`].
pub struct Iter<'a, T> {
    chunks: &'a [Arc<Vec<T>>],
    front_chunk: usize,
    front_index: usize,
    back_chunk: usize,
    back_index: usize,
}

impl<'a, T> Iterator for Iter<'a, T> {
    type Item = &'a T;

    fn next(&mut self) -> Option<Self::Item> {
        while self.front_chunk < self.back_chunk {
            let chunk = &self.chunks[self.front_chunk];
            if self.front_index < chunk.len() {
                let value = &chunk[self.front_index];
                self.front_index += 1;
                if self.front_index >= chunk.len() {
                    self.front_chunk += 1;
                    self.front_index = 0;
                }
                return Some(value);
            }
            self.front_chunk += 1;
            self.front_index = 0;
        }
        None
    }
}

impl<T> DoubleEndedIterator for Iter<'_, T> {
    fn next_back(&mut self) -> Option<Self::Item> {
        while self.front_chunk < self.back_chunk {
            if self.back_index > 0 {
                let chunk_index = self.back_chunk - 1;
                self.back_index -= 1;
                let value = &self.chunks[chunk_index][self.back_index];
                if self.back_index == 0 {
                    self.back_chunk = chunk_index;
                    self.back_index = if chunk_index > 0 {
                        self.chunks[chunk_index - 1].len()
                    } else {
                        0
                    };
                }
                return Some(value);
            }
            if self.back_chunk == 0 {
                break;
            }
            self.back_chunk -= 1;
            self.back_index = if self.back_chunk > 0 {
                self.chunks[self.back_chunk - 1].len()
            } else {
                0
            };
        }
        None
    }
}

impl<'a, T> IntoIterator for &'a ChunkedVec<T> {
    type Item = &'a T;
    type IntoIter = Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<T: Serialize> Serialize for ChunkedVec<T> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.collect_seq(self.iter())
    }
}

impl<'de, T: DeserializeOwned + Clone> Deserialize<'de> for ChunkedVec<T> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let values = Vec::<T>::deserialize(deserializer)?;
        Ok(Self::from_vec(values))
    }
}

#[cfg(test)]
mod tests {
    use super::ChunkedVec;

    #[test]
    fn chunked_vec_matches_vec_ops_and_serde() {
        let mut chunked = ChunkedVec::new();
        let mut expected = Vec::new();
        for value in 0_u32..700 {
            chunked.push(value);
            expected.push(value);
        }
        assert_eq!(chunked.len(), expected.len());
        assert_eq!(chunked.iter().copied().collect::<Vec<_>>(), expected);
        assert_eq!(
            chunked.iter().rev().copied().collect::<Vec<_>>(),
            expected.iter().rev().copied().collect::<Vec<_>>()
        );
        assert_eq!(chunked.last(), expected.last());
        assert_eq!(chunked[257], expected[257]);
        chunked.truncate(600);
        expected.truncate(600);
        assert_eq!(chunked, ChunkedVec::from(expected.clone()));
        chunked.remove_front(300);
        expected.drain(0..300);
        assert_eq!(chunked.iter().copied().collect::<Vec<_>>(), expected);
        assert_eq!(chunked.len(), expected.len());
        let encoded = serde_json::to_value(&chunked).expect("serialize");
        assert_eq!(encoded.as_array().map(Vec::len), Some(expected.len()));
        let decoded: ChunkedVec<u32> = serde_json::from_value(encoded).expect("deserialize");
        assert_eq!(decoded, chunked);
    }
}
