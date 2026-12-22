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

impl CellPos {
    #[inline]
    #[must_use]
    pub const fn along(self, axis: Axis) -> u32 {
        match axis {
            Axis::Row => self.row.0,
            Axis::Column => self.col.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Axis {
    Row,
    Column,
}

impl Axis {
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::Row => Self::Column,
            Self::Column => Self::Row,
        }
    }
}

/// The last number that a [`Row`] or a [`Col`] can have.
pub(crate) const LAST_LINE: u32 = u32::MAX - 1;

/// Neighbouring rows or neighbouring columns; the last one belongs to it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Span {
    pub(crate) first: u32,
    pub(crate) last: u32,
}

impl Span {
    /// `None` when `last` comes before `first` or is no row or column.
    #[inline]
    #[must_use]
    pub const fn new(first: u32, last: u32) -> Option<Self> {
        if first <= last && last <= LAST_LINE {
            Some(Self { first, last })
        } else {
            None
        }
    }

    #[inline]
    #[must_use]
    pub const fn first(self) -> u32 {
        self.first
    }

    #[inline]
    #[must_use]
    pub const fn last(self) -> u32 {
        self.last
    }

    pub(crate) const fn covers(self, other: Self) -> bool {
        self.first <= other.first && other.last <= self.last
    }

    pub(crate) const fn meets(self, other: Self) -> bool {
        self.first <= other.last && other.first <= self.last
    }

    pub(crate) fn intersection(self, other: Self) -> Option<Self> {
        self.meets(other).then(|| Self {
            first: self.first.max(other.first),
            last: self.last.min(other.last),
        })
    }

    pub(crate) fn before(self, line: u32) -> Option<Self> {
        (self.first < line).then(|| Self {
            last: self.last.min(line - 1),
            ..self
        })
    }

    pub(crate) fn from(self, line: u32) -> Option<Self> {
        (line <= self.last).then(|| Self {
            first: self.first.max(line),
            ..self
        })
    }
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
        self.span(Axis::Row).meets(other.span(Axis::Row))
            && self.span(Axis::Column).meets(other.span(Axis::Column))
    }

    #[inline]
    #[must_use]
    pub const fn covers(self, other: Self) -> bool {
        self.span(Axis::Row).covers(other.span(Axis::Row))
            && self.span(Axis::Column).covers(other.span(Axis::Column))
    }

    #[inline]
    #[must_use]
    pub const fn span(self, axis: Axis) -> Span {
        match axis {
            Axis::Row => Span {
                first: self.first.row.0,
                last: self.last.row.0,
            },
            Axis::Column => Span {
                first: self.first.col.0,
                last: self.last.col.0,
            },
        }
    }

    #[must_use]
    pub fn intersection(self, other: Self) -> Option<Self> {
        let rows = self.span(Axis::Row).intersection(other.span(Axis::Row))?;
        let columns = self
            .span(Axis::Column)
            .intersection(other.span(Axis::Column))?;
        Some(
            self.with_span(Axis::Row, rows)
                .with_span(Axis::Column, columns),
        )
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
            let (span, inner) = (middle.span(axis), removed.span(axis));
            let around = [span.before(inner.first), span.from(inner.last + 1)];
            pieces.extend(
                around
                    .into_iter()
                    .flatten()
                    .map(|rest| middle.with_span(axis, rest)),
            );
            middle = middle.with_span(axis, inner);
        }
        pieces
    }

    #[inline]
    #[must_use]
    pub(crate) const fn with_span(mut self, axis: Axis, span: Span) -> Self {
        match axis {
            Axis::Row => {
                self.first.row = Row(span.first);
                self.last.row = Row(span.last);
            }
            Axis::Column => {
                self.first.col = Col(span.first);
                self.last.col = Col(span.last);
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
