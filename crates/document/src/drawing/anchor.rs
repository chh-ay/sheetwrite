//! Where an object that floats over the cells is: a chart, a picture or a
//! slicer. The rules for moved cells are the ones measured in Excel.

use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Lines;
use sheetwrite_base::place::Row;
use sheetwrite_base::shift::Cut;
use sheetwrite_base::shift::LineShift;

use sheetwrite_base::number::number_conversion::fits;

use crate::drawing::emu::Emu;
use crate::record::{one_of, record, Fields, Input, ObjectWriter, Record};

record! {
    /// A cell and the distance into it. The edge between two rows belongs to the
    /// lower one, with the distance 0.
    Corner {
        cell: CellPos = "cell",
        x_offset: Emu = "xOffsetInEmu",
        y_offset: Emu = "yOffsetInEmu",
    }
}

record! {
    Size {
        width: Emu = "widthInEmu",
        height: Emu = "heightInEmu",
    }
}

record! {
    AnchorAtCell {
        corner: Corner = "corner",
        size: Size = "size",
    }
}

record! {
    AnchorAtPosition {
        from_left: Emu = "fromLeftInEmu",
        from_top: Emu = "fromTopInEmu",
        size: Size = "size",
    }
}

/// From the top left corner to the bottom right one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    from: Corner,
    to: Corner,
}

one_of! {
    /// A span moves and sizes with its cells.
    Anchor {
        Span(Span) = "span",
        /// Moves with its cells and keeps its size.
        Cell(AnchorAtCell) = "cell",
        /// Neither: a distance from the top left corner of the sheet.
        Fixed(AnchorAtPosition) = "fixed",
    }
}

/// A row or a column, and the distance into it.
type Place = (u32, Emu);

impl Corner {
    const fn place(&self, axis: Axis) -> Place {
        match axis {
            Axis::Row => (self.cell.row.index(), self.y_offset),
            Axis::Column => (self.cell.col.index(), self.x_offset),
        }
    }

    /// A place past the end of the sheet becomes its last line.
    const fn with_place(mut self, axis: Axis, place: Place) -> Self {
        let last_line = (axis.length() - 1, Emu::ZERO);
        let (line, offset) = if place.0 > last_line.0 {
            last_line
        } else {
            place
        };

        match axis {
            Axis::Row => {
                self.cell.row = Row::new(line).expect("the line is at most the last one");
                self.y_offset = offset;
            }
            Axis::Column => {
                self.cell.col = Col::new(line).expect("the line is at most the last one");
                self.x_offset = offset;
            }
        }

        self
    }
}

impl Span {
    /// `None` when `to` is above `from` or left of it.
    #[must_use]
    pub fn new(from: Corner, to: Corner) -> Option<Self> {
        let is_ordered = [Axis::Row, Axis::Column]
            .into_iter()
            .all(|axis| from.place(axis) <= to.place(axis));

        is_ordered.then_some(Self { from, to })
    }

    #[must_use]
    pub const fn from(&self) -> &Corner {
        &self.from
    }

    #[must_use]
    pub const fn to(&self) -> &Corner {
        &self.to
    }

    const fn ends(&self, axis: Axis) -> Ends {
        [self.from.place(axis), self.to.place(axis)]
    }

    fn with_ends(&self, axis: Axis, [start, end]: Ends) -> Self {
        let from = self.from.clone().with_place(axis, start);
        let to = self.to.clone().with_place(axis, end);

        // Both can be past the end of the sheet.
        let last = to.place(axis).max(from.place(axis));
        Self {
            from,
            to: to.with_place(axis, last),
        }
    }

    fn after_shift(&self, shift: LineShift) -> Option<Self> {
        let axis = shift.axis();
        let ends = self.ends(axis);
        let is_gone = matches!(shift, LineShift::Remove(removed) if lies_in(ends, removed));

        (!is_gone).then(|| self.with_ends(axis, after_shift(ends, shift)))
    }
}

/// Where an object starts and ends along one axis.
type Ends = [Place; 2];

/// An object goes along with moved lines only when all of it lies in them.
/// Otherwise they are removed and inserted.
fn after_shift(ends: Ends, shift: LineShift) -> Ends {
    match shift {
        LineShift::Insert(inserted) => with_inserted(ends, inserted),
        LineShift::Remove(removed) => ends.map(|end| closed(end, removed)),
        LineShift::Move(moved) if lies_in(ends, moved.from()) => {
            ends.map(|end| translated(end, moved.from(), moved.landing()))
        }
        LineShift::Move(moved) => {
            let without = ends.map(|end| closed(end, moved.from()));
            with_inserted(without, moved.landing())
        }
    }
}

/// An object that ends at the edge where the lines are inserted stays.
fn with_inserted([start, end]: Ends, inserted: Lines) -> Ends {
    let moves_whole = start.0 >= inserted.first();
    let moves_end = moves_whole || end > start_of(inserted);

    [
        opened(start, inserted, moves_whole),
        opened(end, inserted, moves_end),
    ]
}

/// Whether all of the object lies in these lines. One without a height on their
/// edge doesn't.
fn lies_in([start, end]: Ends, lines: Lines) -> bool {
    let (first_edge, last_edge) = (start_of(lines), end_of(lines));

    start >= first_edge && end <= last_edge && end > first_edge && start < last_edge
}

const fn start_of(lines: Lines) -> Place {
    (lines.first(), Emu::ZERO)
}

const fn end_of(lines: Lines) -> Place {
    (lines.last() + 1, Emu::ZERO)
}

/// Whether an object that ends at `place` ends in these lines. Their far edge
/// belongs to them.
fn holds_end(lines: Lines, place: Place) -> bool {
    start_of(lines) < place && place <= end_of(lines)
}

const fn holds_start(lines: Lines, (line, _): Place) -> bool {
    lines.first() <= line && line <= lines.last()
}

const fn opened((line, offset): Place, inserted: Lines, moves: bool) -> Place {
    if moves {
        (line + inserted.count(), offset)
    } else {
        (line, offset)
    }
}

/// A place in a removed line becomes the edge where the lines were.
const fn closed((line, offset): Place, removed: Lines) -> Place {
    if line < removed.first() {
        (line, offset)
    } else if line <= removed.last() {
        start_of(removed)
    } else {
        (line - removed.count(), offset)
    }
}

/// The same distance as from `source` to `target`, and no further than the
/// first line of the sheet.
const fn translated((line, offset): Place, source: Lines, target: Lines) -> Place {
    match (line + target.first()).checked_sub(source.first()) {
        Some(moved_line) => (moved_line, offset),
        None => (0, Emu::ZERO),
    }
}

/// A new sheet's row of 20 pixels and column of 64.
const USUAL_ROW_HEIGHT: u64 = 190_500;
const USUAL_COLUMN_WIDTH: u64 = 609_600;

impl AnchorAtCell {
    /// The end is an estimate, as if all lines had their usual size: the document
    /// doesn't know how high a row is that fits its text.
    fn ends(&self, axis: Axis) -> Ends {
        let start = self.corner.place(axis);
        let (length, usual) = match axis {
            Axis::Row => (self.size.height, USUAL_ROW_HEIGHT),
            Axis::Column => (self.size.width, USUAL_COLUMN_WIDTH),
        };

        let distance = start.1.get() + length.get();
        let line = u64::from(start.0) + distance.div_euclid(usual);
        let end_line = fits(
            u32::try_from(line),
            "two of the longest lengths are 287 million rows",
        );
        let end = Emu::new(distance % usual).expect("a usual line is far below the longest length");

        [start, (end_line, end)]
    }

    fn after_shift(&self, shift: LineShift) -> Self {
        let axis = shift.axis();
        let [start, _] = after_shift(self.ends(axis), shift);

        Self {
            corner: self.corner.clone().with_place(axis, start),
            size: self.size.clone(),
        }
    }
}

impl Anchor {
    /// `None` when all its cells were deleted.
    pub(crate) fn after_shift(&self, shift: LineShift) -> Option<Self> {
        match self {
            Self::Span(span) => span.after_shift(shift).map(Self::Span),
            Self::Cell(cell) => Some(Self::Cell(cell.after_shift(shift))),
            Self::Fixed(_) => Some(self.clone()),
        }
    }

    /// Whether it follows cells that move only in these columns, or in these
    /// rows.
    pub(crate) fn follows_across(&self, across: Lines) -> bool {
        match self {
            Self::Span(span) => {
                holds_start(across, span.from.place(across.axis()))
                    && span.to.place(across.axis()) <= end_of(across)
            }
            Self::Cell(cell) => holds_start(across, cell.corner.place(across.axis())),
            Self::Fixed(_) => false,
        }
    }

    /// Excel asks only for the bottom right corner.
    pub(crate) fn follows_cut(&self, source: &[Lines; 2]) -> bool {
        source.iter().all(|&lines| {
            let [_, end] = match self {
                Self::Span(span) => span.ends(lines.axis()),
                Self::Cell(cell) => cell.ends(lines.axis()),
                Self::Fixed(_) => return false,
            };

            holds_end(lines, end)
        })
    }

    pub(crate) fn after_cut(&self, cut: Cut) -> Self {
        [Axis::Row, Axis::Column]
            .into_iter()
            .fold(self.clone(), |anchor, axis| {
                let (source, target) = (cut.source().lines(axis), cut.target().lines(axis));
                let moved = |place| translated(place, source, target);

                match anchor {
                    Self::Span(span) => {
                        let after = span.ends(axis).map(moved);
                        Self::Span(span.with_ends(axis, after))
                    }
                    Self::Cell(AnchorAtCell { corner, size }) => {
                        let after = moved(corner.place(axis));
                        Self::Cell(AnchorAtCell {
                            corner: corner.with_place(axis, after),
                            size,
                        })
                    }
                    Self::Fixed(_) => anchor,
                }
            })
    }
}

impl Record for Span {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["from", "to"]);
        let (from, to): (Corner, Corner) = (fields.field("from"), fields.field("to"));
        let start = from.clone();

        input.checked(Self::new(from, to), || Self {
            from: start.clone(),
            to: start,
        })
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("from", &self.from);
        object.field("to", &self.to);
        object.close();
    }
}

#[cfg(test)]
mod tests;
