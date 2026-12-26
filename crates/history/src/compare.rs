use std::fmt;

use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::CellPos;
use sheetwrite_document::cells::BlockCell;
use sheetwrite_document::cells::BlockContent;
use sheetwrite_document::cells::BlockStyles;
use sheetwrite_document::cells::CellBlock;
use sheetwrite_document::cells::CellOffset;

/// Why cells were not compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareFault {
    /// Nobody knows what the cell holds.
    NotLoaded(CellPos),
    /// The later version has no such row or column.
    OutsideSheet(CellPos),
    /// The window does not hold the cell.
    OutsideWindow(CellPos),
    /// The block holds only content or only styles.
    PartOfBlock,
    /// The list of shared styles does not say what this style of the version is.
    UnknownStyle(u32),
}

impl fmt::Display for CompareFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (reason, cell) = match self {
            Self::NotLoaded(cell) => ("is not loaded", *cell),
            Self::OutsideSheet(cell) => ("is outside the sheet", *cell),
            Self::OutsideWindow(cell) => ("is outside the window", *cell),
            Self::PartOfBlock => {
                return formatter.write_str("the window lacks content or styles");
            }
            Self::UnknownStyle(style) => {
                return write!(formatter, "style {style} has no shared number");
            }
        };

        write!(
            formatter,
            "the cell in row {} and column {}, counted from 0, {reason}",
            cell.row.index(),
            cell.col.index()
        )
    }
}

impl std::error::Error for CompareFault {}

/// What changed in a cell. It compares what was typed, not what was calculated: a
/// formula with another result but the same text is no change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Difference {
    /// Another literal, or a formula in place of a literal, or the reverse.
    pub value: bool,
    /// The formula, or whether there is one.
    pub formula: bool,
    pub style: bool,
    /// `None` when both versions have something in the cell, or neither.
    pub presence: Option<Presence>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Added,
    Removed,
}

impl Difference {
    pub(crate) fn is_none(self) -> bool {
        self == Self::default()
    }
}

/// The number of "no format of its own", in each version and shared.
const NO_STYLE: u32 = 0;

/// Some cells of one version.
#[derive(Clone, Copy, Debug)]
pub struct Window<'a> {
    first: CellPos,
    content: BlockContent<'a>,
    styles: BlockStyles<'a>,
    shared_styles: &'a [u32],
}

impl<'a> Window<'a> {
    /// `first` is where the first cell of `cells` stands in its version. A workbook numbers its
    /// own styles. `shared_styles` holds, for each of these numbers, one that means the same in
    /// both versions; 0 stays 0.
    pub fn new(
        first: CellPos,
        cells: &'a CellBlock,
        shared_styles: &'a [u32],
    ) -> Result<Self, CompareFault> {
        if shared_styles.first() != Some(&NO_STYLE) {
            return Err(CompareFault::UnknownStyle(NO_STYLE));
        }
        let (Some(content), Some(styles)) = (cells.content(), cells.styles()) else {
            return Err(CompareFault::PartOfBlock);
        };

        Ok(Self {
            first,
            content,
            styles,
            shared_styles,
        })
    }

    pub(crate) fn cell(&self, at: CellPos) -> Result<Cell<'a>, CompareFault> {
        let offset = |line: u32, first: u32| {
            let distance = line.checked_sub(first);
            distance.ok_or(CompareFault::OutsideWindow(at))
        };
        let place = CellOffset {
            row: offset(at.row.index(), self.first.row.index())?,
            column: offset(at.col.index(), self.first.col.index())?,
        };
        let (Some(source), Some(style)) = (self.content.cell(place), self.styles.style(place))
        else {
            return Err(CompareFault::OutsideWindow(at));
        };
        if matches!(source, BlockCell::NotLoaded) {
            return Err(CompareFault::NotLoaded(at));
        }

        let shared_style = self.shared_styles.get(usize_from_u32(style));
        Ok(Cell {
            source,
            style: *shared_style.ok_or(CompareFault::UnknownStyle(style))?,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Cell<'a> {
    source: BlockCell<'a>,
    style: u32,
}

impl Cell<'_> {
    /// A cell on a row or column that the version did not have.
    const MISSING: Self = Self {
        source: BlockCell::Blank,
        style: NO_STYLE,
    };

    const fn is_empty(&self) -> bool {
        matches!(self.source, BlockCell::Blank)
    }

    const fn is_formula(&self) -> bool {
        matches!(self.source, BlockCell::Formula(_))
    }
}

/// The difference of a cell on a row or column that the earlier version lacks.
pub(crate) fn added(later: Cell<'_>) -> Difference {
    difference(Cell::MISSING, later)
}

/// The same for the later version.
pub(crate) fn removed(earlier: Cell<'_>) -> Difference {
    difference(earlier, Cell::MISSING)
}

pub(crate) fn difference(before: Cell<'_>, later: Cell<'_>) -> Difference {
    let style = before.style != later.style;
    if before.source.same_source(&later.source) {
        return Difference {
            style,
            ..Difference::default()
        };
    }

    let presence = match (before.is_empty(), later.is_empty()) {
        (true, _) => Some(Presence::Added),
        (false, true) => Some(Presence::Removed),
        (false, false) => None,
    };
    let is_literal = !(before.is_formula() && later.is_formula());

    Difference {
        value: presence.is_none() && is_literal,
        formula: before.is_formula() || later.is_formula(),
        style,
        presence,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_blocks::{block, Input};

    const NOTHING: Difference = Difference {
        value: false,
        formula: false,
        style: false,
        presence: None,
    };
    const VALUE: Difference = Difference {
        value: true,
        ..NOTHING
    };
    const FORMULA: Difference = Difference {
        formula: true,
        ..NOTHING
    };
    const ADDED: Difference = Difference {
        presence: Some(Presence::Added),
        ..NOTHING
    };

    fn row_of(cells: &[Input]) -> CellBlock {
        block(1, u32::try_from(cells.len()).unwrap(), cells)
    }

    fn at(cells: &CellBlock, column: u32, style: u32) -> Cell<'_> {
        let source = cells.content().unwrap().cell(CellOffset { row: 0, column });
        Cell {
            source: source.unwrap(),
            style,
        }
    }

    #[test]
    fn compares_sources_by_content_across_string_tables() {
        let before = row_of(&[Input::Text("b"), Input::Text("a"), Input::Formula("=A1")]);
        let after = row_of(&[Input::Text("a"), Input::Text("b"), Input::Formula("=A1")]);

        for (earlier, later, expected) in [(1, 0, NOTHING), (0, 0, VALUE), (2, 2, NOTHING)] {
            assert_eq!(
                difference(at(&before, earlier, 0), at(&after, later, 0)),
                expected
            );
        }
    }

    #[test]
    fn names_added_removed_formula_and_style_changes() {
        let before = row_of(&[
            Input::Empty,
            Input::Number(1.0),
            Input::Number(2.0),
            Input::Formula("=1"),
        ]);
        let after = row_of(&[
            Input::Number(5.0),
            Input::Empty,
            Input::Formula("=2"),
            Input::Formula("=2"),
        ]);
        let removed = Difference {
            presence: Some(Presence::Removed),
            ..NOTHING
        };
        let value_and_formula = Difference {
            formula: true,
            ..VALUE
        };
        let added_formula = Difference {
            formula: true,
            ..ADDED
        };

        for (column, expected) in (0..).zip([ADDED, removed, value_and_formula, FORMULA]) {
            assert_eq!(
                difference(at(&before, column, 0), at(&after, column, 0)),
                expected
            );
        }
        assert!(difference(at(&before, 1, 1), at(&before, 1, 2)).style);
        assert_eq!(added(at(&after, 2, 0)), added_formula);
        assert_eq!(added(at(&after, 1, 0)), NOTHING);
        assert!(added(at(&after, 1, 3)).style);
    }
}
