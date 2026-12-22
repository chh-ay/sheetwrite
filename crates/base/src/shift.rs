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
