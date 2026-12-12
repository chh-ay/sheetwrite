//! Typed slab ids. A slab is a `Vec<T>` whose entries other structures name by
//! a `u32` position; [`SlabId<T>`] is that position, typed by the entry it
//! names, so a slab is indexed by the id it stores and an id of one slab cannot
//! index another.

use crate::convert::{u32_from_usize, usize_from_u32};
use std::cmp::Ordering;
use std::fmt;
use std::marker::PhantomData;
use std::ops::{Index, IndexMut};

/// The position of an entry in a `Vec<T>` slab.
pub(crate) struct SlabId<T> {
    raw: u32,
    entry: PhantomData<T>,
}

assert_size!(SlabId<u64>, 4);

impl<T> SlabId<T> {
    /// No entry: an absent link, block or page.
    pub(crate) const NONE: Self = Self::from_raw(u32::MAX);

    /// The id a structure stored as a plain `u32`.
    #[inline]
    pub(crate) const fn from_raw(raw: u32) -> Self {
        Self {
            raw,
            entry: PhantomData,
        }
    }

    /// The id as a `u32`, for directories, tags and transfer bytes.
    #[inline]
    pub(crate) const fn raw(self) -> u32 {
        self.raw
    }

    /// The entry's position in its slab.
    #[inline]
    pub(crate) const fn index(self) -> usize {
        usize_from_u32(self.raw)
    }

    #[inline]
    pub(crate) const fn is_none(self) -> bool {
        self.raw == u32::MAX
    }

    #[inline]
    pub(crate) const fn is_some(self) -> bool {
        !self.is_none()
    }

    /// The id the next entry pushed onto `slab` takes.
    #[inline]
    pub(crate) fn next(slab: &[T]) -> Self {
        Self::from_raw(u32_from_usize(slab.len()))
    }

    /// The ids of every entry of `slab`, in order.
    pub(crate) fn all(slab: &[T]) -> impl Iterator<Item = Self> {
        (0..u32_from_usize(slab.len())).map(Self::from_raw)
    }
}

impl<T> Clone for SlabId<T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for SlabId<T> {}

impl<T> PartialEq for SlabId<T> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}

impl<T> Eq for SlabId<T> {}

impl<T> PartialOrd for SlabId<T> {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for SlabId<T> {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        self.raw.cmp(&other.raw)
    }
}

impl<T> fmt::Debug for SlabId<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "#{}", self.raw)
    }
}

impl<T> Index<SlabId<T>> for [T] {
    type Output = T;

    #[inline]
    fn index(&self, id: SlabId<T>) -> &T {
        &self[id.index()]
    }
}

impl<T> IndexMut<SlabId<T>> for [T] {
    #[inline]
    fn index_mut(&mut self, id: SlabId<T>) -> &mut T {
        &mut self[id.index()]
    }
}

impl<T> Index<SlabId<T>> for Vec<T> {
    type Output = T;

    #[inline]
    fn index(&self, id: SlabId<T>) -> &T {
        &self[id.index()]
    }
}

impl<T> IndexMut<SlabId<T>> for Vec<T> {
    #[inline]
    fn index_mut(&mut self, id: SlabId<T>) -> &mut T {
        &mut self[id.index()]
    }
}

/// Sorts and deduplicates `ids` as raw `u32`s in their own allocation, so
/// every id type shares the `u32` sort's code instead of compiling its own.
pub(crate) fn sort_dedup<T>(ids: Vec<SlabId<T>>) -> Vec<SlabId<T>> {
    let mut raw: Vec<u32> = ids.into_iter().map(SlabId::raw).collect();
    raw.sort_unstable();
    raw.dedup();
    raw.into_iter().map(SlabId::from_raw).collect()
}

/// Takes a free entry of `slab` or appends `value`, returning its id.
pub(crate) fn allocate<T>(slab: &mut Vec<T>, free: &mut Vec<SlabId<T>>, value: T) -> SlabId<T> {
    if let Some(id) = free.pop() {
        slab[id] = value;
        return id;
    }

    let id = SlabId::next(slab);
    slab.push(value);
    id
}
