use crate::lines::{Axis, Lines};

/// A row of Excel's sheet, counted from 0. A sheet can have fewer rows.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Row(u32);

/// A column of Excel's sheet, counted from 0. A sheet can have fewer columns.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Col(u32);

impl Row {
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
    /// Row by row, from left to right.
    pub fn cells(self) -> impl Iterator<Item = CellPos> {
        let columns = self.first.col.index()..=self.last.col.index();
        let rows = self.first.row.index()..=self.last.row.index();

        rows.filter_map(Row::new).flat_map(move |row| {
            let in_row = columns.clone().filter_map(Col::new);
            in_row.map(move |column| CellPos { row, col: column })
        })
    }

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

    #[inline]
    #[must_use]
    pub const fn lines(self, axis: Axis) -> Lines {
        let (first, last) = match axis {
            Axis::Row => (self.first.row.0, self.last.row.0),
            Axis::Column => (self.first.col.0, self.last.col.0),
        };
        Lines { axis, first, last }
    }

    pub fn rows(self) -> impl Iterator<Item = Row> {
        (self.first.row.0..=self.last.row.0).map(Row)
    }

    pub fn columns(self) -> impl Iterator<Item = Col> {
        (self.first.col.0..=self.last.col.0).map(Col)
    }

    #[must_use]
    pub fn intersection(self, other: Self) -> Option<Self> {
        let rows = self.lines(Axis::Row).intersection(other.lines(Axis::Row))?;
        let columns = self
            .lines(Axis::Column)
            .intersection(other.lines(Axis::Column))?;
        Some(self.with_lines(rows).with_lines(columns))
    }

    /// The smallest area with all cells of both.
    #[must_use]
    pub fn around(self, other: Self) -> Self {
        Self {
            first: CellPos {
                row: self.first.row.min(other.first.row),
                col: self.first.col.min(other.first.col),
            },
            last: CellPos {
                row: self.last.row.max(other.last.row),
                col: self.last.col.max(other.last.col),
            },
        }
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

    /// Areas that together hold the cells outside every one of `holes`, from
    /// top to bottom.
    #[must_use]
    pub fn without_all(self, holes: &[Self]) -> Vec<Self> {
        let mut taken = Vec::new();
        for hole in holes {
            if let Some(inside) = self.intersection(*hole) {
                insert_by_start(&mut taken, inside, Axis::Row);
            }
        }

        let mut waiting = taken.into_iter().peekable();
        let mut met: Vec<Self> = Vec::new();
        let mut pieces = Vec::new();
        let mut above = 0;
        let mut first = self.first.row.0;

        while first <= self.last.row.0 {
            met.retain(|hole| hole.last.row.0 >= first);
            while let Some(hole) = waiting.next_if(|hole| hole.first.row.0 <= first) {
                insert_by_start(&mut met, hole, Axis::Column);
            }

            let mut last = self.last.row.0;
            for hole in &met {
                last = last.min(hole.last.row.0);
            }
            if let Some(hole) = waiting.peek() {
                last = last.min(hole.first.row.0 - 1);
            }

            let rows = Lines {
                axis: Axis::Row,
                first,
                last,
            };
            let band = pieces.len();
            self.with_lines(rows).push_gaps(&met, &mut pieces);
            if !join_bands(&mut pieces, above, band) {
                above = band;
            }
            first = last + 1;
        }

        pieces
    }

    /// Adds the columns between `holes`, which span all rows of the area and
    /// come from left to right.
    fn push_gaps(self, holes: &[Self], pieces: &mut Vec<Self>) {
        let mut left = self.first.col.0;
        for hole in holes {
            if hole.first.col.0 > left {
                pieces.push(self.with_columns(left, hole.first.col.0 - 1));
            }
            left = left.max(hole.last.col.0 + 1);
        }

        if left <= self.last.col.0 {
            pieces.push(self.with_columns(left, self.last.col.0));
        }
    }

    const fn with_columns(self, first: u32, last: u32) -> Self {
        self.with_lines(Lines {
            axis: Axis::Column,
            first,
            last,
        })
    }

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

/// Puts `area` where `areas` stay in the order of their first row or column.
/// Most lists come in that order already, and a library sort would add
/// kilobytes to the package.
fn insert_by_start(areas: &mut Vec<Area>, area: Area, axis: Axis) {
    let start = area.lines(axis).first;
    let place = areas.partition_point(|other| other.lines(axis).first <= start);
    areas.insert(place, area);
}

/// Makes the pieces from `above` longer where those from `band` on have the
/// same columns, and says whether they did.
fn join_bands(pieces: &mut Vec<Area>, above: usize, band: usize) -> bool {
    let (earlier, lower) = pieces.split_at_mut(band);
    let upper = &mut earlier[above..];
    let same = upper.len() == lower.len()
        && upper
            .iter()
            .zip(&*lower)
            .all(|(one, other)| one.lines(Axis::Column) == other.lines(Axis::Column));
    if !same {
        return false;
    }

    for (one, other) in upper.iter_mut().zip(&*lower) {
        one.last.row = other.last.row;
    }
    pieces.truncate(band);
    true
}

const fn in_order(one: u32, other: u32) -> (u32, u32) {
    if one <= other {
        (one, other)
    } else {
        (other, one)
    }
}
