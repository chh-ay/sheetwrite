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

/// An edit that moves lines of cells.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LineShift {
    Insert(Lines),
    Remove(Lines),
    /// `to` is where the first line is after the move.
    Move {
        lines: Lines,
        to: u32,
    },
}

/// An edit that moves cells within one sheet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shift {
    Lines(LineShift),
    /// Excel's Insert and Delete with Shift cells: only the part of the lines
    /// inside `across` moves.
    Part {
        shift: LineShift,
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
    #[must_use]
    pub const fn span(self) -> Span {
        Span {
            first: self.first,
            last: self.first.saturating_add(self.count.get() - 1),
        }
    }

    const fn after_insert(self, span: Span) -> Span {
        Span {
            first: self.line_after_insert(span.first),
            last: self.line_after_insert(span.last),
        }
    }

    const fn line_after_insert(self, line: u32) -> u32 {
        if line < self.first {
            return line;
        }
        let moved = line.saturating_add(self.count.get());
        if moved > LAST_LINE {
            LAST_LINE
        } else {
            moved
        }
    }

    const fn after_remove(self, span: Span) -> Option<Span> {
        let removed = self.span();
        if removed.covers(span) {
            return None;
        }
        let count = self.count.get();
        let first = if span.first < removed.first {
            span.first
        } else if span.first <= removed.last {
            removed.first
        } else {
            span.first - count
        };
        let last = if span.last < removed.first {
            span.last
        } else if span.last <= removed.last {
            removed.first - 1
        } else {
            span.last - count
        };
        Some(Span { first, last })
    }
}

impl LineShift {
    #[inline]
    #[must_use]
    pub const fn axis(self) -> Axis {
        match self {
            Self::Insert(lines) | Self::Remove(lines) | Self::Move { lines, .. } => lines.axis,
        }
    }

    #[must_use]
    pub const fn reversed(self) -> Self {
        match self {
            Self::Insert(lines) => Self::Remove(lines),
            Self::Remove(lines) => Self::Insert(lines),
            Self::Move { lines, to } => Self::Move {
                lines: Lines { first: to, ..lines },
                to: lines.first,
            },
        }
    }

    /// Where the lines of `span` are after the edit; `None` when it removes
    /// them all.
    #[inline]
    #[must_use]
    pub const fn carry(self, span: Span) -> Option<Span> {
        match self {
            Self::Insert(lines) => Some(lines.after_insert(span)),
            Self::Remove(lines) => lines.after_remove(span),
            Self::Move { lines, to } => {
                if lines.span().covers(span) {
                    return Some(Span {
                        first: span.first - lines.first + to,
                        last: span.last - lines.first + to,
                    });
                }
                // Excel's Insert Cut Cells: as if removed and inserted again.
                match lines.after_remove(span) {
                    Some(closed) => Some(Lines { first: to, ..lines }.after_insert(closed)),
                    None => None,
                }
            }
        }
    }

    /// Where one line is after the edit; `None` when the edit removes it.
    #[inline]
    #[must_use]
    pub const fn carry_line(self, line: u32) -> Option<u32> {
        match self.carry(Span {
            first: line,
            last: line,
        }) {
            Some(span) => Some(span.first),
            None => None,
        }
    }

    fn pieces(self, area: Area) -> Vec<Area> {
        let axis = self.axis();
        let span = area.span(axis);
        let Self::Move { lines, to } = self else {
            let carried = self.carry(span);
            return carried
                .map(|after| area.with_span(axis, after))
                .into_iter()
                .collect();
        };

        let moved = span
            .intersection(lines.span())
            .and_then(|inside| self.carry(inside));
        let landing = Lines { first: to, ..lines };
        let closed = lines.after_remove(span);
        let above = closed.and_then(|rest| rest.before(to));
        let below = closed
            .and_then(|rest| rest.from(to))
            .map(|rest| landing.after_insert(rest));
        let mut pieces: Vec<Span> = Vec::with_capacity(3);
        for piece in [above, moved, below].into_iter().flatten() {
            match pieces.last_mut() {
                Some(last) if last.last + 1 == piece.first => last.last = piece.last,
                _ => pieces.push(piece),
            }
        }
        pieces
            .into_iter()
            .map(|piece| area.with_span(axis, piece))
            .collect()
    }

    fn carry_area(self, area: Area) -> Carried {
        let before = area.span(self.axis());
        match self.carry(before) {
            None => Carried::Gone,
            Some(after) if after == before => Carried::Same,
            Some(after) => Carried::At(area.with_span(self.axis(), after)),
        }
    }
}

impl Shift {
    #[must_use]
    pub const fn reversed(self) -> Self {
        match self {
            Self::Lines(shift) => Self::Lines(shift.reversed()),
            Self::Part { shift, across } => Self::Part {
                shift: shift.reversed(),
                across,
            },
            Self::Cut(cut) => Self::Cut(cut.reversed()),
        }
    }

    pub fn carry(self, area: Area) -> Carried {
        match self {
            Self::Lines(shift) => shift.carry_area(area),
            Self::Part { shift, across } => {
                let beside = area.span(shift.axis().other());
                if !across.meets(beside) {
                    return Carried::Same;
                }
                let carried = shift.carry_area(area);
                if carried == Carried::Same || across.covers(beside) {
                    carried
                } else {
                    Carried::Split
                }
            }
            Self::Cut(cut) if cut.target() == cut.from => Carried::Same,
            Self::Cut(cut) => {
                let carried = cut.carry_from_source(area);
                if carried == Carried::Same {
                    cut.cover(area)
                } else {
                    carried
                }
            }
        }
    }

    /// The areas that the cells of `area` cover after the edit, without
    /// overlap. More than one means that the edit tore them apart, which
    /// [`Self::carry`] doesn't show for lines that move out of an area.
    #[must_use]
    pub fn pieces(self, area: Area) -> Vec<Area> {
        match self {
            Self::Lines(shift) => shift.pieces(area),
            Self::Part { shift, across } => {
                let beside = shift.axis().other();
                let Some(moving) = area.span(beside).intersection(across) else {
                    return vec![area];
                };
                if shift.carry_area(area) == Carried::Same {
                    return vec![area];
                }
                let part = area.with_span(beside, moving);
                let mut pieces = area.without(part);
                pieces.extend(shift.pieces(part));
                pieces
            }
            Self::Cut(cut) if cut.target() == cut.from => vec![area],
            Self::Cut(cut) => {
                let mut pieces: Vec<_> = area
                    .without(cut.from)
                    .into_iter()
                    .flat_map(|rest| rest.without(cut.target()))
                    .collect();
                pieces.extend(cut.moved_part(area));
                pieces
            }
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

    /// The cut cells of `area`, where they are pasted.
    #[must_use]
    pub fn moved_part(self, area: Area) -> Option<Area> {
        area.intersection(self.from).map(|part| self.moved(part))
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

#[cfg(test)]
mod tests {
    use super::{Carried, Cut, LineShift, Lines, Shift};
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

    fn on_line(at: CellPos, axis: Axis, line: u32) -> CellPos {
        match axis {
            Axis::Row => cell(line, at.col.index()),
            Axis::Column => cell(at.row.index(), line),
        }
    }

    /// Where one line goes, worked out from what each edit means.
    fn line_after(shift: LineShift, line: u32) -> Option<u32> {
        match shift {
            LineShift::Insert(lines) if line >= lines.first => Some(line + lines.count.get()),
            LineShift::Remove(lines) if line >= lines.first => {
                let left = line - lines.first;
                (left >= lines.count.get()).then(|| line - lines.count.get())
            }
            LineShift::Insert(_) | LineShift::Remove(_) => Some(line),
            LineShift::Move { lines, to } => {
                let block = lines.first..lines.first + lines.count.get();
                let others = (0..4 * SIZE).filter(|other| !block.contains(other));
                let mut order: Vec<u32> = others.collect();
                let place = usize::try_from(to).unwrap();
                order.splice(place..place, block);
                (0..)
                    .zip(order)
                    .find_map(|(index, moved)| (moved == line).then_some(index))
            }
        }
    }

    /// Where one cell goes, worked out from what each edit means.
    fn cell_after(shift: Shift, at: CellPos) -> Option<CellPos> {
        let carried = |shift: LineShift| {
            let axis = shift.axis();
            line_after(shift, at.along(axis)).map(|line| on_line(at, axis, line))
        };
        match shift {
            Shift::Lines(moved) => carried(moved),
            Shift::Part {
                shift: moved,
                across,
            } => {
                let beside = at.along(moved.axis().other());
                if (across.first..=across.last).contains(&beside) {
                    carried(moved)
                } else {
                    Some(at)
                }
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

    fn covered(areas: &[Area]) -> Vec<CellPos> {
        let mut all: Vec<_> = areas.iter().copied().flat_map(cells).collect();
        all.sort_unstable();
        all
    }

    /// The cells of new lines inside `area`, which belong to it.
    fn added_inside(shift: Shift, area: Area) -> Vec<CellPos> {
        let (Shift::Lines(LineShift::Insert(added))
        | Shift::Part {
            shift: LineShift::Insert(added),
            ..
        }) = shift
        else {
            return Vec::new();
        };
        let axis = added.axis;
        if area.span(axis).first == added.first {
            return Vec::new();
        }
        let new_lines = added.span();
        cells(area)
            .filter(|&at| at.along(axis) == added.first && cell_after(shift, at) != Some(at))
            .flat_map(|at| {
                (new_lines.first..=new_lines.last).map(move |line| on_line(at, axis, line))
            })
            .collect()
    }

    #[test]
    fn pieces_cover_exactly_the_cells_that_are_left() {
        for_each_edit_and_area(|shift, area| {
            let mut expected = added_inside(shift, area);
            expected.extend(cells(area).filter_map(|at| cell_after(shift, at)));
            expected.sort_unstable();
            assert_eq!(covered(&shift.pieces(area)), expected, "{shift:?} {area:?}");
        });
    }

    #[test]
    fn a_cut_takes_its_part_of_an_area_along() {
        let area = |first, last| Area::new(first, last);
        let cut = Shift::Cut(Cut {
            from: area(cell(2, 2), cell(3, 3)),
            to: cell(8, 5),
        });
        assert_eq!(
            cut.pieces(area(cell(2, 2), cell(5, 3))),
            [area(cell(4, 2), cell(5, 3)), area(cell(8, 5), cell(9, 6))],
            "C3:D6 becomes C5:D6 and F9:G10, as in Excel"
        );
    }

    #[test]
    fn rows_that_leave_an_area_tear_it() {
        let area = Area::new(cell(2, 2), cell(5, 3));
        let moved = |first, count, to| {
            Shift::Lines(LineShift::Move {
                lines: lines(Axis::Row, first, count),
                to,
            })
        };
        assert_eq!(moved(2, 2, 8).pieces(area).len(), 2);
        assert_eq!(moved(2, 2, 4).pieces(area), [area]);
        assert_eq!(moved(7, 2, 3).pieces(area).len(), 2);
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

    fn moves() -> impl Iterator<Item = (Lines, u32)> {
        let cases = [(0, 1, 4), (1, 2, 3), (3, 2, 0), (4, 1, 1), (2, 3, 1)];
        [Axis::Row, Axis::Column]
            .into_iter()
            .flat_map(move |axis| cases.map(|(first, count, to)| (lines(axis, first, count), to)))
    }

    fn shifts() -> Vec<Shift> {
        let edited = [Axis::Row, Axis::Column].into_iter().flat_map(|axis| {
            (0..SIZE).flat_map(move |first| (1..=3).map(move |count| lines(axis, first, count)))
        });
        let edits: Vec<_> = edited
            .flat_map(|lines| [LineShift::Insert(lines), LineShift::Remove(lines)])
            .collect();
        let parts = edits.iter().flat_map(|&shift| {
            [(0, 0), (1, 3), (2, 5), (0, 5)].map(|(first, last)| Shift::Part {
                shift,
                across: Span { first, last },
            })
        });
        let moved = moves().map(|(lines, to)| LineShift::Move { lines, to });
        let cuts = areas(3).flat_map(|from| {
            [cell(0, 0), cell(1, 2), cell(3, 1), cell(4, 4)].map(|to| Shift::Cut(Cut { from, to }))
        });
        let whole = edits.iter().copied().chain(moved).map(Shift::Lines);
        whole.chain(parts).chain(cuts).collect()
    }

    fn for_each_edit_and_area(check: impl Fn(Shift, Area)) {
        for shift in shifts() {
            areas(SIZE).for_each(|area| check(shift, area));
        }
    }

    #[test]
    fn an_area_goes_where_its_cells_go() {
        for_each_edit_and_area(|shift, area| {
            // A range follows moved lines by Excel's rule, tested below.
            if matches!(shift, Shift::Lines(LineShift::Move { .. })) {
                return;
            }
            let places: Vec<_> = cells(area).map(|at| (at, cell_after(shift, at))).collect();
            let left = bounds(places.iter().filter_map(|&(_, after)| after));
            let all_stay = places.iter().all(|&(at, after)| after == Some(at));
            let carried = shift.carry(area);
            assert_eq!(carried == Carried::Same, all_stay, "{shift:?} {area:?}");
            if carried == Carried::Split {
                assert!(left.is_some(), "{shift:?} {area:?}");
            } else {
                assert_eq!(place(carried, area), left, "{shift:?} {area:?}");
            }
        });
    }

    /// Excel's Insert Cut Cells: an area inside the moved lines goes along, any
    /// other changes as if they were removed and inserted again.
    fn after_move(moved: Lines, to: u32, area: Area) -> Option<Area> {
        let landing = Lines { first: to, ..moved };
        if moved.span().covers(area.span(moved.axis)) {
            let shift = Shift::Lines(LineShift::Move { lines: moved, to });
            return bounds(cells(area).filter_map(|at| cell_after(shift, at)));
        }
        let removal = Shift::Lines(LineShift::Remove(moved));
        let closed = place(removal.carry(area), area)?;
        let insertion = Shift::Lines(LineShift::Insert(landing));
        place(insertion.carry(closed), closed)
    }

    #[test]
    fn moved_lines_change_a_span_as_a_removal_and_an_insertion() {
        for (moved, to) in moves() {
            let shift = Shift::Lines(LineShift::Move { lines: moved, to });
            for area in areas(SIZE) {
                let after = place(shift.carry(area), area);
                assert_eq!(after, after_move(moved, to, area), "{shift:?} {area:?}");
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
            cells(Area::new(cell(0, 0), cell(SIZE, SIZE)))
                .filter_map(|at| Some((at, cell_after(shift, at)?)))
                .for_each(|(at, after)| {
                    assert_eq!(cell_after(shift.reversed(), after), Some(at), "{shift:?}");
                });
        }
    }
}
