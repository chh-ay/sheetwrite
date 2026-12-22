use crate::area::{Area, CellPos};
use crate::lines::{Axis, Lines};

/// Whole rows or columns that move to another place on their sheet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LineMove {
    from: Lines,
    landing: Lines,
}

/// An edit that moves whole rows or columns.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LineShift {
    Insert(Lines),
    Remove(Lines),
    Move(LineMove),
}

/// Excel's Insert and Delete with Shift cells: only a part of the lines moves.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PartShift {
    shift: LineShift,
    across: Lines,
}

/// Cells cut from one area and pasted at another, on the same sheet or on
/// another one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cut {
    source: Area,
    target: Area,
}

/// An edit that moves cells within one sheet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shift {
    Lines(LineShift),
    Part(PartShift),
    Cut(Cut),
}

/// Where an area is after an edit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[must_use]
pub enum Carried {
    Same,
    At(Area),
    /// All its cells were removed, pasted over or pushed off the sheet.
    Gone,
    /// Only some of its cells moved or were pasted over, so no single area
    /// holds what is left. What that means depends on what the area is for.
    Split,
}

impl LineMove {
    /// `to` is where the first line is after the move. `None` when the lines
    /// don't fit there.
    #[must_use]
    pub const fn new(from: Lines, to: u32) -> Option<Self> {
        match Lines::new(from.axis, to, from.count()) {
            Some(landing) => Some(Self { from, landing }),
            None => None,
        }
    }

    /// The lines before the move.
    #[inline]
    #[must_use]
    pub const fn from(self) -> Lines {
        self.from
    }

    /// The same lines after the move.
    #[inline]
    #[must_use]
    pub const fn landing(self) -> Lines {
        self.landing
    }

    const fn carry(self, lines: Lines) -> Option<Lines> {
        let Self { from, landing } = self;
        if from.covers(lines) {
            return Some(Lines {
                first: lines.first - from.first + landing.first,
                last: lines.last - from.first + landing.first,
                ..lines
            });
        }
        // Excel's Insert Cut Cells: as if removed and inserted again.
        match after_remove(lines, from) {
            Some(closed) => after_insert(closed, landing),
            None => None,
        }
    }

    /// The places that `lines` have after the move, from first to last.
    fn pieces(self, lines: Lines) -> Vec<Lines> {
        let Self { from, landing } = self;
        let along = lines
            .intersection(from)
            .and_then(|inside| self.carry(inside));
        let closed = after_remove(lines, from);
        let above = closed.and_then(|rest| rest.before(landing.first));
        let below = closed
            .and_then(|rest| rest.from(landing.first))
            .and_then(|rest| after_insert(rest, landing));

        let mut pieces: Vec<Lines> = Vec::with_capacity(3);
        for piece in [above, along, below].into_iter().flatten() {
            match pieces.last_mut() {
                Some(last) if last.last + 1 == piece.first => last.last = piece.last,
                _ => pieces.push(piece),
            }
        }
        pieces
    }
}

/// Lines pushed off the sheet are gone. Lines of which some are left then reach
/// the end of the sheet.
const fn after_insert(lines: Lines, inserted: Lines) -> Option<Lines> {
    let count = inserted.count();
    let first = if lines.first < inserted.first {
        lines.first
    } else {
        lines.first + count
    };
    let last = if lines.last < inserted.first {
        lines.last
    } else {
        lines.last + count
    };
    let end = lines.axis.length() - 1;
    Lines::between(lines.axis, first, if last < end { last } else { end })
}

/// Two or more lines that reach the end of the sheet keep reaching it, as in
/// Excel: without row 1, `A5:A1048576` is `A4:A1048576`.
const fn after_remove(lines: Lines, removed: Lines) -> Option<Lines> {
    if removed.covers(lines) {
        return None;
    }
    let count = removed.count();
    let first = if lines.first < removed.first {
        lines.first
    } else if lines.first <= removed.last {
        removed.first
    } else {
        lines.first - count
    };
    let last = if lines.reach_the_end() || lines.last < removed.first {
        lines.last
    } else if lines.last <= removed.last {
        removed.first - 1
    } else {
        lines.last - count
    };
    Some(Lines {
        first,
        last,
        ..lines
    })
}

impl LineShift {
    #[inline]
    #[must_use]
    pub const fn axis(self) -> Axis {
        match self {
            Self::Insert(lines) | Self::Remove(lines) => lines.axis,
            Self::Move(moved) => moved.from.axis,
        }
    }

    /// The edit that brings the lines back. It doesn't restore every area at the
    /// end of the sheet: a last row that an insert pushed off stays gone, and
    /// `A5:A1048575` keeps the last row that the insert gave it.
    #[must_use]
    pub const fn reversed(self) -> Self {
        match self {
            Self::Insert(lines) => Self::Remove(lines),
            Self::Remove(lines) => Self::Insert(lines),
            Self::Move(LineMove { from, landing }) => Self::Move(LineMove {
                from: landing,
                landing: from,
            }),
        }
    }

    /// Where `lines` are after the edit; `None` when it leaves none of them.
    /// Rows don't move with columns, and all rows or columns of a sheet, as in
    /// `A:A`, stay all of them.
    #[inline]
    #[must_use]
    pub const fn carry(self, lines: Lines) -> Option<Lines> {
        if !same_axis(self.axis(), lines.axis) || lines.is_whole_sheet() {
            return Some(lines);
        }
        match self {
            Self::Insert(inserted) => after_insert(lines, inserted),
            Self::Remove(removed) => after_remove(lines, removed),
            Self::Move(moved) => moved.carry(lines),
        }
    }

    /// Where a row or column of the edited axis is after the edit; `None` when
    /// it is removed or pushed off the sheet.
    #[inline]
    #[must_use]
    pub const fn carry_line(self, line: u32) -> Option<u32> {
        let Some(lines) = Lines::new(self.axis(), line, 1) else {
            return None;
        };
        match self.carry(lines) {
            Some(after) => Some(after.first),
            None => None,
        }
    }

    fn pieces(self, area: Area) -> Vec<Area> {
        let lines = area.lines(self.axis());
        let pieces = match self {
            Self::Move(moved) => moved.pieces(lines),
            Self::Insert(_) | Self::Remove(_) => self.carry(lines).into_iter().collect(),
        };
        pieces
            .into_iter()
            .map(|piece| area.with_lines(piece))
            .collect()
    }

    fn carry_area(self, area: Area) -> Carried {
        let before = area.lines(self.axis());
        match self.carry(before) {
            None => Carried::Gone,
            Some(after) if after == before => Carried::Same,
            Some(after) => Carried::At(area.with_lines(after)),
        }
    }
}

const fn same_axis(one: Axis, other: Axis) -> bool {
    matches!(
        (one, other),
        (Axis::Row, Axis::Row) | (Axis::Column, Axis::Column)
    )
}

impl PartShift {
    /// `across` are the columns in which rows move, or the rows in which
    /// columns move. `None` when both are rows or both are columns.
    #[must_use]
    pub const fn new(shift: LineShift, across: Lines) -> Option<Self> {
        if same_axis(shift.axis(), across.axis) {
            None
        } else {
            Some(Self { shift, across })
        }
    }

    #[inline]
    #[must_use]
    pub const fn shift(self) -> LineShift {
        self.shift
    }

    #[inline]
    #[must_use]
    pub const fn across(self) -> Lines {
        self.across
    }

    fn carry(self, area: Area) -> Carried {
        let beside = area.lines(self.across.axis);
        if !self.across.meets(beside) {
            return Carried::Same;
        }
        let carried = self.shift.carry_area(area);
        if carried == Carried::Same || self.across.covers(beside) {
            carried
        } else {
            Carried::Split
        }
    }

    fn pieces(self, area: Area) -> Vec<Area> {
        let moving = area.lines(self.across.axis).intersection(self.across);
        let Some(inside) = moving else {
            return vec![area];
        };
        if self.shift.carry_area(area) == Carried::Same {
            return vec![area];
        }
        let part = area.with_lines(inside);
        let mut pieces = area.without(part);
        pieces.extend(self.shift.pieces(part));
        pieces
    }
}

impl Cut {
    /// `to` is where the first cell goes. `None` when the cells don't fit there.
    #[must_use]
    pub const fn new(source: Area, to: CellPos) -> Option<Self> {
        let rows = source.lines(Axis::Row).count();
        let columns = source.lines(Axis::Column).count();
        let (Some(to_rows), Some(to_columns)) = (
            Lines::new(Axis::Row, to.row.index(), rows),
            Lines::new(Axis::Column, to.col.index(), columns),
        ) else {
            return None;
        };
        Some(Self {
            source,
            target: source.with_lines(to_rows).with_lines(to_columns),
        })
    }

    #[inline]
    #[must_use]
    pub const fn source(self) -> Area {
        self.source
    }

    #[inline]
    #[must_use]
    pub const fn target(self) -> Area {
        self.target
    }

    /// Where an area of the source sheet is; [`Carried::At`] is on the target
    /// sheet.
    pub const fn carry_from_source(self, area: Area) -> Carried {
        if self.source.covers(area) {
            Carried::At(self.moved(area))
        } else if self.source.intersects(area) {
            Carried::Split
        } else {
            Carried::Same
        }
    }

    /// What is left of an area of the target sheet that no cut cell came from.
    pub const fn cover(self, area: Area) -> Carried {
        if self.target.covers(area) {
            Carried::Gone
        } else if self.target.intersects(area) {
            Carried::Split
        } else {
            Carried::Same
        }
    }

    /// The cut cells of `area`, where they are pasted.
    #[must_use]
    pub fn moved_part(self, area: Area) -> Option<Area> {
        area.intersection(self.source).map(|part| self.moved(part))
    }

    /// `area` lies inside the source.
    const fn moved(self, area: Area) -> Area {
        area.with_lines(self.moved_lines(area, Axis::Row))
            .with_lines(self.moved_lines(area, Axis::Column))
    }

    const fn moved_lines(self, area: Area, axis: Axis) -> Lines {
        let from = self.source.lines(axis).first;
        let to = self.target.lines(axis).first;
        let lines = area.lines(axis);
        Lines {
            axis,
            first: lines.first - from + to,
            last: lines.last - from + to,
        }
    }

    fn carry(self, area: Area) -> Carried {
        if self.source == self.target {
            return Carried::Same;
        }
        let carried = self.carry_from_source(area);
        if carried == Carried::Same {
            self.cover(area)
        } else {
            carried
        }
    }

    fn pieces(self, area: Area) -> Vec<Area> {
        if self.source == self.target {
            return vec![area];
        }
        let mut pieces: Vec<_> = area
            .without(self.source)
            .into_iter()
            .flat_map(|rest| rest.without(self.target))
            .collect();
        pieces.extend(self.moved_part(area));
        pieces
    }
}

impl Shift {
    /// The edit that brings the cells back; see [`LineShift::reversed`] for
    /// areas at the end of the sheet.
    #[must_use]
    pub const fn reversed(self) -> Self {
        match self {
            Self::Lines(shift) => Self::Lines(shift.reversed()),
            Self::Part(PartShift { shift, across }) => Self::Part(PartShift {
                shift: shift.reversed(),
                across,
            }),
            Self::Cut(Cut { source, target }) => Self::Cut(Cut {
                source: target,
                target: source,
            }),
        }
    }

    pub fn carry(self, area: Area) -> Carried {
        match self {
            Self::Lines(shift) => shift.carry_area(area),
            Self::Part(part) => part.carry(area),
            Self::Cut(cut) => cut.carry(area),
        }
    }

    /// The areas that the cells of `area` cover after the edit, without
    /// overlap. More than one means that the edit tore them apart, which
    /// [`Self::carry`] doesn't show for lines that move out of an area.
    #[must_use]
    pub fn pieces(self, area: Area) -> Vec<Area> {
        match self {
            Self::Lines(shift) => shift.pieces(area),
            Self::Part(part) => part.pieces(area),
            Self::Cut(cut) => cut.pieces(area),
        }
    }
}
