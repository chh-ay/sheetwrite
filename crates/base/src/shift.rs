use crate::area::{Area, Axis, CellPos, Span};
use std::num::NonZeroU32;

/// The last number that a row or a column can have.
const LAST_LINE: u32 = u32::MAX - 1;

/// Neighbouring rows, or neighbouring columns.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Lines {
    pub axis: Axis,
    pub first: u32,
    pub count: NonZeroU32,
}

/// An edit that moves cells within one sheet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shift {
    Insert(Lines),
    Remove(Lines),
    /// `to` is where the first line is after the move.
    Move {
        lines: Lines,
        to: u32,
    },
    /// Excel's Insert and Delete with Shift cells: only the part of the lines
    /// inside `across` is inserted or removed.
    InsertCells {
        lines: Lines,
        across: Span,
    },
    RemoveCells {
        lines: Lines,
        across: Span,
    },
    Cut(Cut),
}

/// Cells cut from `from` and pasted with their first cell at `to`, on the same
/// sheet or on another one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cut {
    pub from: Area,
    pub to: CellPos,
}

/// Where an area is after an edit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[must_use]
pub enum Carried {
    Same,
    At(Area),
    /// All its cells were removed or pasted over.
    Gone,
    /// Only some of its cells moved or were pasted over, so no single area
    /// holds what is left. What that means depends on what the area is for.
    Split,
}

impl Lines {
    const fn last(self) -> u32 {
        self.first.saturating_add(self.count.get() - 1)
    }

    fn after_insert(self, span: Span) -> Span {
        let moved = |index: u32| {
            if index < self.first {
                index
            } else {
                index.saturating_add(self.count.get()).min(LAST_LINE)
            }
        };
        Span {
            first: moved(span.first),
            last: moved(span.last),
        }
    }

    const fn after_remove(self, span: Span) -> Option<Span> {
        let (count, last) = (self.count.get(), self.last());
        if self.first <= span.first && span.last <= last {
            return None;
        }
        let first = if span.first < self.first {
            span.first
        } else if span.first <= last {
            self.first
        } else {
            span.first - count
        };
        let end = if span.last < self.first {
            span.last
        } else if span.last <= last {
            self.first - 1
        } else {
            span.last - count
        };
        Some(Span { first, last: end })
    }

    /// As Excel's Insert Cut Cells. A span inside the moved lines moves with
    /// them. Any other span changes as if they were removed and inserted again.
    fn after_move(self, to: u32, span: Span) -> Option<Span> {
        if self.first <= span.first && span.last <= self.last() {
            return Some(Span {
                first: span.first - self.first + to,
                last: span.last - self.first + to,
            });
        }
        let closed = self.after_remove(span)?;
        Some(Self { first: to, ..self }.after_insert(closed))
    }
}

impl Shift {
    #[must_use]
    pub const fn reversed(self) -> Self {
        match self {
            Self::Insert(lines) => Self::Remove(lines),
            Self::Remove(lines) => Self::Insert(lines),
            Self::Move { lines, to } => Self::Move {
                lines: Lines { first: to, ..lines },
                to: lines.first,
            },
            Self::InsertCells { lines, across } => Self::RemoveCells { lines, across },
            Self::RemoveCells { lines, across } => Self::InsertCells { lines, across },
            Self::Cut(cut) => Self::Cut(cut.reversed()),
        }
    }

    pub fn carry(self, area: Area) -> Carried {
        match self {
            Self::Insert(lines) => {
                carry_lines(area, lines.axis, |span| Some(lines.after_insert(span)))
            }
            Self::Remove(lines) => carry_lines(area, lines.axis, |span| lines.after_remove(span)),
            Self::Move { lines, to } => {
                carry_lines(area, lines.axis, |span| lines.after_move(to, span))
            }
            Self::InsertCells { lines, across } => carry_part(area, lines.axis, across, |span| {
                Some(lines.after_insert(span))
            }),
            Self::RemoveCells { lines, across } => {
                carry_part(area, lines.axis, across, |span| lines.after_remove(span))
            }
            Self::Cut(cut) if cut.target() == cut.from => Carried::Same,
            Self::Cut(cut) => match cut.carry_from_source(area) {
                Carried::Same => cut.cover(area),
                carried => carried,
            },
        }
    }
}

impl Cut {
    #[must_use]
    pub const fn target(self) -> Area {
        self.moved(self.from)
    }

    /// Where an area of the source sheet is; [`Carried::At`] is on the target
    /// sheet.
    pub const fn carry_from_source(self, area: Area) -> Carried {
        if self.from.covers(area) {
            Carried::At(self.moved(area))
        } else if self.from.intersects(area) {
            Carried::Split
        } else {
            Carried::Same
        }
    }

    /// What is left of an area of the target sheet that no cut cell came from.
    pub const fn cover(self, area: Area) -> Carried {
        let target = self.target();
        if target.covers(area) {
            Carried::Gone
        } else if target.intersects(area) {
            Carried::Split
        } else {
            Carried::Same
        }
    }

    /// `area` lies inside `from`.
    const fn moved(self, area: Area) -> Area {
        area.with_span(Axis::Row, self.moved_span(area, Axis::Row))
            .with_span(Axis::Column, self.moved_span(area, Axis::Column))
    }

    const fn moved_span(self, area: Area, axis: Axis) -> Span {
        let (from, to) = (self.from.first().along(axis), self.to.along(axis));
        let span = area.span(axis);
        Span {
            first: span.first - from + to,
            last: span.last - from + to,
        }
    }

    const fn reversed(self) -> Self {
        Self {
            from: self.target(),
            to: self.from.first(),
        }
    }
}

fn carry_lines(area: Area, axis: Axis, carry: impl FnOnce(Span) -> Option<Span>) -> Carried {
    let before = area.span(axis);
    match carry(before) {
        None => Carried::Gone,
        Some(after) if after == before => Carried::Same,
        Some(after) => Carried::At(area.with_span(axis, after)),
    }
}

fn carry_part(
    area: Area,
    axis: Axis,
    across: Span,
    carry: impl FnOnce(Span) -> Option<Span>,
) -> Carried {
    let beside = area.span(axis.other());
    if !across.meets(beside) {
        return Carried::Same;
    }
    let carried = carry_lines(area, axis, carry);
    if across.covers(beside) || carried == Carried::Same {
        carried
    } else {
        Carried::Split
    }
}

#[cfg(test)]
mod tests {
    use super::{Carried, Cut, Lines, Shift};
    use crate::area::{Area, Axis, CellPos, Col, Row, Span};
    use std::num::NonZeroU32;

    const SIZE: u32 = 6;

    fn cell(row: u32, column: u32) -> CellPos {
        CellPos {
            row: Row::new(row).unwrap(),
            col: Col::new(column).unwrap(),
        }
    }

    fn lines(axis: Axis, first: u32, count: u32) -> Lines {
        Lines {
            axis,
            first,
            count: NonZeroU32::new(count).unwrap(),
        }
    }

    fn areas(size: u32) -> impl Iterator<Item = Area> {
        let corners =
            move || (0..size).flat_map(move |row| (0..size).map(move |col| cell(row, col)));
        corners().flat_map(move |first| {
            corners()
                .filter(move |last| first.row <= last.row && first.col <= last.col)
                .map(move |last| Area::new(first, last))
        })
    }

    fn cells(area: Area) -> impl Iterator<Item = CellPos> {
        let (rows, columns) = (area.span(Axis::Row), area.span(Axis::Column));
        (rows.first..=rows.last)
            .flat_map(move |row| (columns.first..=columns.last).map(move |col| cell(row, col)))
    }

    /// Where one cell goes, worked out from what each edit means.
    fn cell_after(shift: Shift, at: CellPos) -> Option<CellPos> {
        let along = |axis| at.along(axis);
        let placed = |axis, index| match axis {
            Axis::Row => cell(index, at.col.index()),
            Axis::Column => cell(at.row.index(), index),
        };
        let whole = Span {
            first: 0,
            last: u32::MAX,
        };
        let inserted = |edit: Lines, across: Span| {
            let beside = along(edit.axis.other());
            let index = along(edit.axis);
            if index < edit.first || beside < across.first || across.last < beside {
                at
            } else {
                placed(edit.axis, index + edit.count.get())
            }
        };
        let removed = |edit: Lines, across: Span| {
            let beside = along(edit.axis.other());
            let index = along(edit.axis);
            if index < edit.first || beside < across.first || across.last < beside {
                Some(at)
            } else if index < edit.first + edit.count.get() {
                None
            } else {
                Some(placed(edit.axis, index - edit.count.get()))
            }
        };
        match shift {
            Shift::Insert(edit) => Some(inserted(edit, whole)),
            Shift::Remove(edit) => removed(edit, whole),
            Shift::InsertCells { lines, across } => Some(inserted(lines, across)),
            Shift::RemoveCells { lines, across } => removed(lines, across),
            Shift::Move { lines, to } => {
                let mut order: Vec<u32> = (0..4 * SIZE).collect();
                let first = lines.first as usize;
                let block: Vec<u32> = order
                    .drain(first..first + lines.count.get() as usize)
                    .collect();
                order.splice(to as usize..to as usize, block);
                let index = order.iter().position(|&line| line == along(lines.axis));
                index.map(|line| placed(lines.axis, line as u32))
            }
            Shift::Cut(cut) => {
                if cut.from.contains(at) {
                    let (row, col) = (cut.from.first().row.index(), cut.from.first().col.index());
                    return Some(cell(
                        at.row.index() - row + cut.to.row.index(),
                        at.col.index() - col + cut.to.col.index(),
                    ));
                }
                (!cut.target().contains(at)).then_some(at)
            }
        }
    }

    fn bounds(mut places: impl Iterator<Item = CellPos>) -> Option<Area> {
        let first = places.next()?;
        Some(places.fold(Area::new(first, first), |area, at| {
            let (from, to) = (area.first(), area.last());
            Area::new(
                cell(
                    from.row.index().min(at.row.index()),
                    from.col.index().min(at.col.index()),
                ),
                cell(
                    to.row.index().max(at.row.index()),
                    to.col.index().max(at.col.index()),
                ),
            )
        }))
    }

    fn shifts() -> Vec<Shift> {
        let mut all = Vec::new();
        for axis in [Axis::Row, Axis::Column] {
            for first in 0..SIZE {
                for count in 1..=3 {
                    let edit = lines(axis, first, count);
                    all.extend([Shift::Insert(edit), Shift::Remove(edit)]);
                    for (from, last) in [(0, 0), (1, 3), (2, 5), (0, 5)] {
                        let across = Span { first: from, last };
                        all.push(Shift::InsertCells {
                            lines: edit,
                            across,
                        });
                        all.push(Shift::RemoveCells {
                            lines: edit,
                            across,
                        });
                    }
                }
            }
        }
        for from in areas(3) {
            for to in [cell(0, 0), cell(1, 2), cell(3, 1), cell(4, 4)] {
                all.push(Shift::Cut(Cut { from, to }));
            }
        }
        all
    }

    #[test]
    fn an_area_goes_where_its_cells_go() {
        for shift in shifts() {
            for area in areas(SIZE) {
                let places: Vec<_> = cells(area).map(|at| (at, cell_after(shift, at))).collect();
                let left = bounds(places.iter().filter_map(|&(_, place)| place));
                let all_stay = places.iter().all(|&(at, place)| place == Some(at));
                let carried = shift.carry(area);
                match carried {
                    Carried::Same => assert!(all_stay, "{shift:?} {area:?}"),
                    Carried::At(after) => {
                        assert!(!all_stay, "{shift:?} {area:?}");
                        assert_eq!(left, Some(after), "{shift:?} {area:?}");
                    }
                    Carried::Gone => assert_eq!(left, None, "{shift:?} {area:?}"),
                    Carried::Split => {
                        assert!(!all_stay && left.is_some(), "{shift:?} {area:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn moved_lines_change_a_span_as_a_removal_and_an_insertion() {
        for axis in [Axis::Row, Axis::Column] {
            for (first, count, to) in [(0, 1, 4), (1, 2, 3), (3, 2, 0), (4, 1, 1), (2, 3, 1)] {
                let moved = lines(axis, first, count);
                let shift = Shift::Move { lines: moved, to };
                for area in areas(SIZE) {
                    let inside =
                        cells(area).all(|at| (first..first + count).contains(&at.along(axis)));
                    let expected = if inside {
                        bounds(cells(area).filter_map(|at| cell_after(shift, at)))
                    } else {
                        let removed = place(Shift::Remove(moved).carry(area), area);
                        let landing = Shift::Insert(lines(axis, to, count));
                        removed.and_then(|rest| place(landing.carry(rest), rest))
                    };
                    assert_eq!(
                        place(shift.carry(area), area),
                        expected,
                        "{shift:?} {area:?}"
                    );
                }
            }
        }
    }

    fn place(carried: Carried, before: Area) -> Option<Area> {
        match carried {
            Carried::Same => Some(before),
            Carried::At(after) => Some(after),
            Carried::Gone | Carried::Split => None,
        }
    }

    #[test]
    fn the_reversed_edit_brings_every_cell_back() {
        for shift in shifts() {
            for at in cells(Area::new(cell(0, 0), cell(SIZE, SIZE))) {
                if let Some(after) = cell_after(shift, at) {
                    assert_eq!(cell_after(shift.reversed(), after), Some(at), "{shift:?}");
                }
            }
        }
    }
}
