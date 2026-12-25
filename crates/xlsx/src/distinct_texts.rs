use std::hash::{BuildHasher, BuildHasherDefault};

use rustc_hash::{FxHashMap, FxHasher};
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};

/// Texts in the order in which they came, each kept once.
#[derive(Debug, Clone, Default)]
pub(crate) struct DistinctTexts {
    text: String,
    /// Where each text ends; it starts where the one before ends.
    ends: Vec<usize>,
    /// The last text with this hash.
    places: FxHashMap<u64, u32>,
    /// For each text, the one before it with the same hash.
    earlier: Vec<Option<u32>>,
}

impl DistinctTexts {
    pub(crate) fn index_of(&mut self, text: &str) -> u32 {
        self.find(text).unwrap_or_else(|| self.add(text))
    }

    pub(crate) fn find(&self, text: &str) -> Option<u32> {
        let mut candidate = self.places.get(&hash_of(text)).copied();
        while let Some(index) = candidate {
            if self.get(usize_from_u32(index)) == text {
                return Some(index);
            }

            candidate = self.earlier[usize_from_u32(index)];
        }

        None
    }

    fn add(&mut self, text: &str) -> u32 {
        let index = self.add_apart(text);
        self.earlier[usize_from_u32(index)] = self.places.insert(hash_of(text), index);
        index
    }

    /// Adds a text whose place no equal text gets.
    pub(crate) fn add_apart(&mut self, text: &str) -> u32 {
        let index = u32_from_usize(self.ends.len());
        self.text.push_str(text);
        self.ends.push(self.text.len());
        self.earlier.push(None);
        index
    }

    pub(crate) const fn len(&self) -> usize {
        self.ends.len()
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &str> {
        (0..self.len()).map(|index| self.get(index))
    }

    /// All of them, one after the other.
    pub(crate) fn joined(&self) -> &str {
        &self.text
    }

    fn get(&self, index: usize) -> &str {
        let start = index.checked_sub(1).map_or(0, |before| self.ends[before]);
        &self.text[start..self.ends[index]]
    }
}

fn hash_of(text: &str) -> u64 {
    BuildHasherDefault::<FxHasher>::default().hash_one(text)
}
