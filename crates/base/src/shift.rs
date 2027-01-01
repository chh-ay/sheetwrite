use crate::area::{Area, CellPos};
use crate::lines::{Axis, Lines};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LineMove {
    from: Lines,
    landing: Lines,
}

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cut {
    source: Area,
    target: Area,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shift {
    Lines(LineShift),
    Part(PartShift),
    Cut(Cut),
}

/// Where a reference points after an edit, as Excel changes formulas, names,
/// print areas and the ranges of rules.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[must_use]
pub enum Carried {
    Same,
    At(Area),
    Gone,
}

/// Where a reference to the source sheet points after a cut to another sheet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[must_use]
pub enum CutAway {
    /// All its cells were cut, so it points to the target sheet now.
    Taken(Area),
    /// It still points to the source sheet, without an end that was cut off.
    Left(Area),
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

    #[inline]
    #[must_use]
    pub const fn from(self) -> Lines {
        self.from
    }

    #[inline]
    #[must_use]
    pub const fn landing(self) -> Lines {
        self.landing
    }

    const fn carry(self, lines: Lines) -> Option<Lines> {
        let Self { from, landing } = self;
        if from.first == landing.first {
            return Some(lines);
        }
        if from.covers(lines) {
            return Some(Lines {
                first: lines.first - from.first + landing.first,
                last: lines.last - from.first + landing.first,
                ..lines
            });
        }
        let stayed = match after_remove(lines, from) {
            Some(closed) => match after_insert(closed, landing) {
                Some(stayed) => stayed,
                None => return None,
            },
            None => return None,
        };

        // Excel's Insert Cut Cells: the range runs over the lines that stayed
        // and what landed between them. An edge in the block goes along
        // outwards, and inwards only when the block reached over that edge.
        let is_up = landing.first < from.first;
        let before = if is_up {
            landing.first
        } else {
            landing.last + 1
        };
        let lands_inside = lines.first < before && before <= lines.last;
        let first_goes =
            from.contains(lines.first) && (is_up || (from.first < lines.first && lands_inside));
        let last_goes =
            from.contains(lines.last) && (!is_up || (from.last > lines.last && lands_inside));

        Some(Lines {
            first: if first_goes {
                lines.first - from.first + landing.first
            } else {
                stayed.first
            },
            last: if last_goes {
                lines.last - from.first + landing.first
            } else {
                stayed.last
            },
            ..lines
        })
    }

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

    /// The parts of `area` that stay whole, each before and after the edit. What
    /// is removed or pushed off the sheet is in none of them.
    ///
    /// Two parts can lie side by side after the edit: a delete between them
    /// joined them, but the cells that a copy holds for them are still apart.
    pub fn split(self, area: Area) -> impl Iterator<Item = (Area, Area)> {
        let axis = self.axis();
        let mut waiting = Some(area.lines(axis));

        let parts = std::iter::from_fn(move || {
            let rest = waiting?;
            let last = self
                .edges()
                .into_iter()
                .filter(|&edge| edge > rest.first)
                .fold(rest.last, |last, edge| last.min(edge - 1));
            waiting = rest.from(last + 1);

            Some(Lines { last, ..rest })
        });

        parts.filter_map(move |part| {
            let landing = self.carry_line(part.first)?;
            let count = (part.last - part.first + 1).min(axis.length() - landing);
            let placed = |first| Lines {
                axis,
                first,
                last: first + count - 1,
            };

            Some((
                area.with_lines(placed(part.first)),
                area.with_lines(placed(landing)),
            ))
        })
    }

    /// Whether `area` stays where it is or moves as one. Lines put in right below it or right of
    /// it count as a part of it, because an insert extends the rules there.
    #[must_use]
    pub fn leaves_whole(self, area: Area) -> bool {
        let lines = area.lines(self.axis());
        let is_at_its_end =
            matches!(self, Self::Insert(inserted) if inserted.first == lines.last + 1);
        lines.is_whole_sheet()
            || (!is_at_its_end && self.split(area).any(|(before, _)| before == area))
    }

    fn cells_after(self, area: Area) -> impl Iterator<Item = Area> {
        self.split(area).map(|(_, after)| after)
    }

    /// The lines that move differently than the line before them.
    const fn edges(self) -> [u32; 3] {
        match self {
            Self::Insert(lines) => [lines.first; 3],
            Self::Remove(lines) => [lines.first, lines.last + 1, lines.last + 1],
            Self::Move(LineMove { from, landing }) => {
                let landing_edge = if landing.first < from.first {
                    landing.first
                } else {
                    landing.last + 1
                };
                [from.first, from.last + 1, landing_edge]
            }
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
        if self.across.covers(beside) {
            self.shift.carry_area(area)
        } else if self.across.meets(beside) {
            self.carry_partly(area)
        } else {
            Carried::Same
        }
    }

    /// A reference that only some of the shifted lines cross keeps its place.
    /// Excel makes one exception: when an insert would push its last cells off
    /// the sheet, its start moves on without them.
    const fn carry_partly(self, area: Area) -> Carried {
        let LineShift::Insert(inserted) = self.shift else {
            return Carried::Same;
        };
        let lines = area.lines(inserted.axis);
        let first = lines.first + inserted.count();
        let last_pushed_off = lines.last + inserted.count() >= lines.axis.length();
        if lines.is_whole_sheet() || lines.first < inserted.first || !last_pushed_off {
            return Carried::Same;
        }
        match Lines::between(lines.axis, first, lines.last) {
            Some(after) => Carried::At(area.with_lines(after)),
            None => Carried::Same,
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

    fn cells_after(self, area: Area) -> Vec<Area> {
        let moving = area.lines(self.across.axis).intersection(self.across);
        let Some(inside) = moving else {
            return vec![area];
        };
        let last = area.lines(self.shift.axis()).last;
        if self.shift.edges().iter().all(|&edge| edge > last) {
            return vec![area];
        }
        let part = area.with_lines(inside);
        let mut cells = area.without(part);
        cells.extend(self.shift.cells_after(part));
        cells
    }
}

impl Cut {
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

    #[must_use]
    pub const fn reversed(self) -> Self {
        Self {
            source: self.target,
            target: self.source,
        }
    }

    pub fn cut_away(self, area: Area) -> CutAway {
        if self.source.covers(area) {
            return CutAway::Taken(self.moved(area));
        }
        let left = self.end_held(area).map(|axis| {
            let lines = area.lines(axis);
            area.with_lines(lines.without_end(self.source.lines(axis)))
        });
        CutAway::Left(left.unwrap_or(area))
    }

    /// Where a reference to the target sheet points when none of its cells were
    /// cut; `None` when all of them were pasted over. A paste over one end
    /// shortens the reference only if it reaches past that end.
    #[must_use]
    pub fn paste_over(self, area: Area) -> Option<Area> {
        if self.target.covers(area) {
            return None;
        }
        let past_an_end = one_end_in(self.target, area).filter(|&axis| {
            let (pasted, lines) = (self.target.lines(axis), area.lines(axis));
            pasted.first < lines.first || lines.last < pasted.last
        });
        Some(past_an_end.map_or(area, |axis| {
            let lines = area.lines(axis);
            area.with_lines(lines.without_end(self.target.lines(axis)))
        }))
    }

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

    /// The axis along which the cut holds one end of `area`, and not all of it.
    fn end_held(self, area: Area) -> Option<Axis> {
        one_end_in(self.source, area).filter(|&axis| !area.lines(axis).is_whole_sheet())
    }

    fn carry(self, area: Area) -> Carried {
        if self.source == self.target {
            return Carried::Same;
        }
        if self.source.covers(area) {
            return Carried::At(self.moved(area));
        }
        let along = self
            .end_held(area)
            .filter(|axis| self.source.lines(axis.other()) == self.target.lines(axis.other()));
        let after = if let Some(axis) = along {
            Some(area.with_lines(self.follow_end(area.lines(axis))))
        } else if self.target.covers(area) {
            self.moved_part(area)
        } else if self.source.holds_a_corner_of(area) {
            Some(area)
        } else {
            self.paste_over(area)
        };
        match after {
            None => Carried::Gone,
            Some(place) if place == area => Carried::Same,
            Some(place) => Carried::At(place),
        }
    }

    /// Where `lines` are when one end of them moves along their axis: around
    /// the cells that stay and the ones that moved. An end that jumps past the
    /// other one is not followed.
    fn follow_end(self, lines: Lines) -> Lines {
        let (cut, pasted) = (self.source.lines(lines.axis), self.target.lines(lines.axis));
        let end_at = |line: u32| line - cut.first + pasted.first;
        let (first, last) = if cut.first <= lines.first {
            if pasted.first > lines.last {
                return lines;
            }
            let moved = end_at(lines.first);
            // A cut from outside that lands inside takes the end to its cell.
            if cut.first < lines.first && pasted.last < lines.last {
                (moved, lines.last)
            } else {
                (moved.min(cut.last + 1), lines.last.max(pasted.last))
            }
        } else {
            if pasted.last < lines.first {
                return lines;
            }
            let moved = end_at(lines.last);
            if lines.last < cut.last && lines.first < pasted.first {
                (lines.first, moved)
            } else {
                (lines.first.min(pasted.first), moved.max(cut.first - 1))
            }
        };
        Lines {
            first,
            last,
            ..lines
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

/// The axis along which `block` holds one end of `area`, across its whole
/// width, and not the other end.
fn one_end_in(block: Area, area: Area) -> Option<Axis> {
    [Axis::Row, Axis::Column].into_iter().find(|axis| {
        let (held, lines) = (block.lines(*axis), area.lines(*axis));
        let one_end = held.contains(lines.first) != held.contains(lines.last);
        one_end && block.lines(axis.other()).covers(area.lines(axis.other()))
    })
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
            Self::Cut(cut) => Self::Cut(cut.reversed()),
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
    /// overlap. More than one means that the edit tore them apart, which a
    /// reference, and so [`Self::carry`], doesn't show.
    #[must_use]
    pub fn pieces(self, area: Area) -> Vec<Area> {
        match self {
            Self::Lines(shift) => shift.pieces(area),
            Self::Part(part) => part.pieces(area),
            Self::Cut(cut) => cut.pieces(area),
        }
    }

    /// Where the cells of `area` are after the edit, without overlap. The cells that an insert
    /// opens between them aren't among them, unlike in [`Self::pieces`]: an object grows over
    /// those, but nobody has written them.
    #[must_use]
    pub fn cells_after(self, area: Area) -> Vec<Area> {
        match self {
            Self::Lines(shift) => shift.cells_after(area).collect(),
            Self::Part(part) => part.cells_after(area),
            Self::Cut(cut) => cut.pieces(area),
        }
    }
}
