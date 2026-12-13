//! Typed sheet handles. A sheet keeps the handle it was added with until the
//! store drops it: removal marks it dead and reordering tabs leaves it alone,
//! so the store's per-sheet vectors index by [`SheetHandle`] while tab positions
//! stay plain `usize`.

use crate::convert::{u32_from_usize, usize_from_u32};
use std::ops::{Index, IndexMut};

/// The handle of one sheet: its position in the store's per-sheet vectors.
/// JavaScript passes and receives it as a plain `u32`.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct SheetHandle(u32);

assert_size!(SheetHandle, 4);

impl SheetHandle {
    /// No sheet: a reference whose sheet name is not resolved yet, the rows
    /// of a stored table, or the formula sheet a defined name's definition
    /// is rewritten as, so that a row or column edit moves only the
    /// references that name their sheet. Serializes as `u32::MAX`.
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

    /// Whether this is [`Self::NONE`], which names no sheet.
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

impl<T> Index<SheetHandle> for [T] {
    type Output = T;

    #[inline]
    fn index(&self, sheet: SheetHandle) -> &T {
        &self[sheet.index()]
    }
}

impl<T> IndexMut<SheetHandle> for [T] {
    #[inline]
    fn index_mut(&mut self, sheet: SheetHandle) -> &mut T {
        &mut self[sheet.index()]
    }
}

impl<T> Index<SheetHandle> for Vec<T> {
    type Output = T;

    #[inline]
    fn index(&self, sheet: SheetHandle) -> &T {
        &self[sheet.index()]
    }
}

impl<T> IndexMut<SheetHandle> for Vec<T> {
    #[inline]
    fn index_mut(&mut self, sheet: SheetHandle) -> &mut T {
        &mut self[sheet.index()]
    }
}
