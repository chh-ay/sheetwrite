/// A row, counted from 0. It may lie past the end of its sheet, or of Excel's.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Row(u32);

/// A column, counted from 0. It may lie past the end of its sheet, or of Excel's.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Col(u32);

impl Row {
    /// `None` for `u32::MAX`, so that the row after any row still has a number.
    #[inline]
    #[must_use]
    pub const fn new(index: u32) -> Option<Self> {
        if index == u32::MAX {
            None
        } else {
            Some(Self(index))
        }
    }

    #[inline]
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }
}

impl Col {
    /// `None` for `u32::MAX`, as for a [`Row`].
    #[inline]
    #[must_use]
    pub const fn new(index: u32) -> Option<Self> {
        if index == u32::MAX {
            None
        } else {
            Some(Self(index))
        }
    }

    #[inline]
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// One cell's place on its sheet, ordered by row and then by column.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct CellPos {
    pub row: Row,
    pub col: Col,
}

/// A rectangle of at least one cell; its last row and column belong to it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Area {
    first: CellPos,
    last: CellPos,
}

impl Area {
    /// The rectangle between two opposite corners, in any order.
    #[must_use]
    pub const fn new(corner: CellPos, opposite: CellPos) -> Self {
        let (top, bottom) = in_order(corner.row.0, opposite.row.0);
        let (left, right) = in_order(corner.col.0, opposite.col.0);
        Self {
            first: CellPos {
                row: Row(top),
                col: Col(left),
            },
            last: CellPos {
                row: Row(bottom),
                col: Col(right),
            },
        }
    }

    #[inline]
    #[must_use]
    pub const fn first(self) -> CellPos {
        self.first
    }

    #[inline]
    #[must_use]
    pub const fn last(self) -> CellPos {
        self.last
    }

    #[inline]
    #[must_use]
    pub const fn contains(self, cell: CellPos) -> bool {
        self.intersects(Self {
            first: cell,
            last: cell,
        })
    }

    #[inline]
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        self.first.row.0 <= other.last.row.0
            && other.first.row.0 <= self.last.row.0
            && self.first.col.0 <= other.last.col.0
            && other.first.col.0 <= self.last.col.0
    }
}

const fn in_order(one: u32, other: u32) -> (u32, u32) {
    if one <= other {
        (one, other)
    } else {
        (other, one)
    }
}
