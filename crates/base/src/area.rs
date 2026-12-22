use crate::lines::{Axis, Lines};

/// A row of Excel's sheet, counted from 0. A sheet can have fewer rows.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Row(u32);

/// A column of Excel's sheet, counted from 0. A sheet can have fewer columns.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Col(u32);

impl Row {
    /// `None` past Excel's last row.
    #[inline]
    #[must_use]
    pub const fn new(index: u32) -> Option<Self> {
        if index < Axis::Row.length() {
            Some(Self(index))
        } else {
            None
        }
    }

    #[inline]
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }
}

impl Col {
    /// `None` past Excel's last column.
    #[inline]
    #[must_use]
    pub const fn new(index: u32) -> Option<Self> {
        if index < Axis::Column.length() {
            Some(Self(index))
        } else {
            None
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

impl CellPos {
    pub const A1: Self = Self {
        row: Row(0),
        col: Col(0),
    };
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
        self.covers(Self {
            first: cell,
            last: cell,
        })
    }

    #[inline]
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        self.lines(Axis::Row).meets(other.lines(Axis::Row))
            && self.lines(Axis::Column).meets(other.lines(Axis::Column))
    }

    #[inline]
    #[must_use]
    pub const fn covers(self, other: Self) -> bool {
        self.lines(Axis::Row).covers(other.lines(Axis::Row))
            && self.lines(Axis::Column).covers(other.lines(Axis::Column))
    }

    pub(crate) const fn holds_a_corner_of(self, other: Self) -> bool {
        let (rows, columns) = (self.lines(Axis::Row), self.lines(Axis::Column));
        (rows.contains(other.first.row.0) || rows.contains(other.last.row.0))
            && (columns.contains(other.first.col.0) || columns.contains(other.last.col.0))
    }

    /// The rows or the columns of the area.
    #[inline]
    #[must_use]
    pub const fn lines(self, axis: Axis) -> Lines {
        let (first, last) = match axis {
            Axis::Row => (self.first.row.0, self.last.row.0),
            Axis::Column => (self.first.col.0, self.last.col.0),
        };
        Lines { axis, first, last }
    }

    #[must_use]
    pub fn intersection(self, other: Self) -> Option<Self> {
        let rows = self.lines(Axis::Row).intersection(other.lines(Axis::Row))?;
        let columns = self
            .lines(Axis::Column)
            .intersection(other.lines(Axis::Column))?;
        Some(self.with_lines(rows).with_lines(columns))
    }

    /// Up to four areas that together hold the cells outside `hole`.
    #[must_use]
    pub fn without(self, hole: Self) -> Vec<Self> {
        let Some(removed) = self.intersection(hole) else {
            return vec![self];
        };
        let mut pieces = Vec::new();
        let mut middle = self;
        for axis in [Axis::Row, Axis::Column] {
            let inner = removed.lines(axis);
            let outer = middle.lines(axis);
            let around = [outer.before(inner.first), outer.from(inner.last + 1)];
            pieces.extend(
                around
                    .into_iter()
                    .flatten()
                    .map(|rest| middle.with_lines(rest)),
            );
            middle = middle.with_lines(inner);
        }
        pieces
    }

    /// The area with other rows, or other columns.
    #[inline]
    #[must_use]
    pub const fn with_lines(mut self, lines: Lines) -> Self {
        match lines.axis {
            Axis::Row => {
                self.first.row = Row(lines.first);
                self.last.row = Row(lines.last);
            }
            Axis::Column => {
                self.first.col = Col(lines.first);
                self.last.col = Col(lines.last);
            }
        }
        self
    }
}

const fn in_order(one: u32, other: u32) -> (u32, u32) {
    if one <= other {
        (one, other)
    } else {
        (other, one)
    }
}
