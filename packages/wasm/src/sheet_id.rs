//! Typed sheet handles. A sheet keeps the handle it was added with until the
//! store drops it: removal marks it dead and reordering tabs leaves it alone,
//! so the store's per-sheet vectors index by [`SheetId`] while tab positions
//! stay plain `usize`.

use crate::convert::{u32_from_usize, usize_from_u32};
use std::ops::{Index, IndexMut};

/// The handle of one sheet: its position in the store's per-sheet vectors.
/// JavaScript passes and receives it as a plain `u32`.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct SheetId(u32);

assert_size!(SheetId, 4);

impl SheetId {
    /// No sheet: a reference whose sheet name is not resolved yet, or a
    /// workbook-scoped defined name. Serializes as `u32::MAX`.
    pub(crate) const NONE: Self = Self(u32::MAX);

    /// The handle JavaScript, transfer bytes or a packed key hold as a `u32`.
    #[inline]
    pub(crate) const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    /// The handle of the sheet at `index` in a per-sheet vector.
    #[inline]
    pub(crate) fn from_index(index: usize) -> Self {
        Self(u32_from_usize(index))
    }

    /// The handle as a `u32`, for JavaScript, transfer bytes and packed keys.
    #[inline]
    pub(crate) const fn raw(self) -> u32 {
        self.0
    }

    /// The sheet's position in the store's per-sheet vectors.
    #[inline]
    pub(crate) const fn index(self) -> usize {
        usize_from_u32(self.0)
    }

    #[inline]
    pub(crate) const fn is_none(self) -> bool {
        self.0 == u32::MAX
    }

    /// The handles of every entry of the per-sheet vector `sheets`, in order.
    pub(crate) fn all<T>(sheets: &[T]) -> impl Iterator<Item = Self> {
        (0..u32_from_usize(sheets.len())).map(Self)
    }

    /// The entries of a per-sheet iterator, each with its handle.
    pub(crate) fn enumerate<I: Iterator>(sheets: I) -> impl Iterator<Item = (Self, I::Item)> {
        (0..).map(Self).zip(sheets)
    }
}

impl<T> Index<SheetId> for [T] {
    type Output = T;

    #[inline]
    fn index(&self, sheet: SheetId) -> &T {
        &self[sheet.index()]
    }
}

impl<T> IndexMut<SheetId> for [T] {
    #[inline]
    fn index_mut(&mut self, sheet: SheetId) -> &mut T {
        &mut self[sheet.index()]
    }
}

impl<T> Index<SheetId> for Vec<T> {
    type Output = T;

    #[inline]
    fn index(&self, sheet: SheetId) -> &T {
        &self[sheet.index()]
    }
}

impl<T> IndexMut<SheetId> for Vec<T> {
    #[inline]
    fn index_mut(&mut self, sheet: SheetId) -> &mut T {
        &mut self[sheet.index()]
    }
}
