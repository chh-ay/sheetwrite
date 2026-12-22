use crate::area::{Area, Axis, CellPos, Span, LAST_LINE};

/// One or more neighbouring rows, or neighbouring columns.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Lines {
    axis: Axis,
    first: u32,
    count: u32,
}

/// Lines that move to another place on their sheet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LineMove {
    lines: Lines,
    to: u32,
}

/// An edit that moves lines of cells.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LineShift {
    /// The sheet refuses an insert that it has no room for. What this moves
    /// therefore stays far below the last number that a line can have.
    Insert(Lines),
    Remove(Lines),
    Move(LineMove),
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
    from: Area,
    to: CellPos,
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
    /// `None` for no lines, and for lines past the last one there can be.
    #[must_use]
    pub const fn new(axis: Axis, first: u32, count: u32) -> Option<Self> {
        if count == 0 || first > LAST_LINE || count - 1 > LAST_LINE - first {
            return None;
        }
        Some(Self { axis, first, count })
    }

    #[inline]
    #[must_use]
    pub const fn axis(self) -> Axis {
        self.axis
    }

    #[inline]
    #[must_use]
    pub const fn first(self) -> u32 {
        self.first
    }

    #[inline]
    #[must_use]
    pub const fn count(self) -> u32 {
        self.count
    }

    #[inline]
    #[must_use]
    pub const fn span(self) -> Span {
        Span {
            first: self.first,
            last: self.first + (self.count - 1),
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
        debug_assert!(
            line <= LAST_LINE - self.count,
            "the sheet has room for the inserted lines"
        );
        line + self.count
    }

    const fn after_remove(self, span: Span) -> Option<Span> {
        let removed = self.span();
        if removed.covers(span) {
            return None;
        }
        let first = if span.first < removed.first {
            span.first
        } else if span.first <= removed.last {
            removed.first
        } else {
            span.first - self.count
        };
        let last = if span.last < removed.first {
            span.last
        } else if span.last <= removed.last {
            removed.first - 1
        } else {
            span.last - self.count
        };
        Some(Span { first, last })
    }
}

impl LineMove {
    /// `to` is where the first line is after the move. `None` when the lines
    /// don't fit there.
    #[must_use]
    pub const fn new(lines: Lines, to: u32) -> Option<Self> {
        match Lines::new(lines.axis, to, lines.count) {
            Some(_) => Some(Self { lines, to }),
            None => None,
        }
    }

    /// The lines before the move.
    #[inline]
    #[must_use]
    pub const fn lines(self) -> Lines {
        self.lines
    }

    /// The same lines after the move.
    #[inline]
    #[must_use]
    pub const fn landing(self) -> Lines {
        Lines {
            first: self.to,
            ..self.lines
        }
    }

    const fn reversed(self) -> Self {
        Self {
            lines: self.landing(),
            to: self.lines.first,
        }
    }

    const fn carry(self, span: Span) -> Option<Span> {
        let Self { lines, to } = self;
        if lines.span().covers(span) {
            return Some(Span {
                first: span.first - lines.first + to,
                last: span.last - lines.first + to,
            });
        }
        // Excel's Insert Cut Cells: as if removed and inserted again.
        match lines.after_remove(span) {
            Some(closed) => Some(self.landing().after_insert(closed)),
            None => None,
        }
    }
}

impl LineShift {
    #[inline]
    #[must_use]
    pub const fn axis(self) -> Axis {
        match self {
            Self::Insert(lines) | Self::Remove(lines) => lines.axis,
            Self::Move(moved) => moved.lines.axis,
        }
    }

    #[must_use]
    pub const fn reversed(self) -> Self {
        match self {
            Self::Insert(lines) => Self::Remove(lines),
            Self::Remove(lines) => Self::Insert(lines),
            Self::Move(moved) => Self::Move(moved.reversed()),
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
            Self::Move(moved) => moved.carry(span),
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
        let Self::Move(moved) = self else {
            let carried = self.carry(span);
            return carried
                .map(|after| area.with_span(axis, after))
                .into_iter()
                .collect();
        };

        let landing = moved.landing();
        let along = span
            .intersection(moved.lines.span())
            .and_then(|inside| self.carry(inside));
        let closed = moved.lines.after_remove(span);
        let above = closed.and_then(|rest| rest.before(landing.first));
        let below = closed
            .and_then(|rest| rest.from(landing.first))
            .map(|rest| landing.after_insert(rest));
        let mut pieces: Vec<Span> = Vec::with_capacity(3);
        for piece in [above, along, below].into_iter().flatten() {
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
    /// `None` when the cells don't fit at `to`.
    #[must_use]
    pub const fn new(from: Area, to: CellPos) -> Option<Self> {
        let last = from.last();
        let rows = last.row.index() - from.first().row.index();
        let columns = last.col.index() - from.first().col.index();
        if rows > LAST_LINE - to.row.index() || columns > LAST_LINE - to.col.index() {
            return None;
        }
        Some(Self { from, to })
    }

    #[inline]
    #[must_use]
    pub const fn source(self) -> Area {
        self.from
    }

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
