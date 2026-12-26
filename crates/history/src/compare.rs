use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_document::cells::{
    BlockCell, BlockContent, BlockSize, BlockStyles, CellBlock, CellOffset,
};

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

/// Some cells of one version.
#[derive(Clone, Copy, Debug)]
pub struct Window<'a> {
    size: BlockSize,
    content: BlockContent<'a>,
    styles: BlockStyles<'a>,
    shared_styles: &'a [u32],
}

impl<'a> Window<'a> {
    /// A workbook numbers its own styles. `shared_styles` holds, for each of these
    /// numbers, one that means the same in both versions; a style that it lacks keeps
    /// its own. `None` when the block lacks content or styles.
    #[must_use]
    pub fn new(cells: &'a CellBlock, shared_styles: &'a [u32]) -> Option<Self> {
        Some(Self {
            size: cells.size(),
            content: cells.content()?,
            styles: cells.styles()?,
            shared_styles,
        })
    }

    pub(crate) fn holds(&self, first: CellOffset, size: BlockSize) -> bool {
        let fits = |start: u32, count: u32, length: u32| {
            start.checked_add(count).is_some_and(|end| end <= length)
        };

        fits(first.row, size.rows.get(), self.size.rows.get())
            && fits(first.column, size.columns.get(), self.size.columns.get())
    }

    pub(crate) fn cell(&self, at: CellOffset) -> Option<Cell<'a>> {
        let style = self.styles.style(at)?;
        let shared_style = self.shared_styles.get(usize_from_u32(style));

        Some(Cell {
            source: self.content.cell(at)?,
            style: shared_style.copied().unwrap_or(style),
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
        style: 0,
    };

    /// A cell that isn't loaded counts as empty: nobody knows what changed there.
    const fn is_empty(&self) -> bool {
        matches!(self.source, BlockCell::Blank | BlockCell::NotLoaded)
    }

    const fn is_formula(&self) -> bool {
        matches!(self.source, BlockCell::Formula(_))
    }

    fn same_source(&self, other: &Cell<'_>) -> bool {
        (self.is_empty() && other.is_empty()) || self.source.same_source(&other.source)
    }
}

pub(crate) fn difference(earlier: Option<Cell<'_>>, later: Cell<'_>) -> Difference {
    let before = earlier.unwrap_or(Cell::MISSING);
    let style = before.style != later.style;
    if before.same_source(&later) {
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
                difference(Some(at(&before, earlier, 0)), at(&after, later, 0)),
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
                difference(Some(at(&before, column, 0)), at(&after, column, 0)),
                expected
            );
        }
        assert!(difference(Some(at(&before, 1, 1)), at(&before, 1, 2)).style);
        assert_eq!(difference(None, at(&after, 2, 0)), added_formula);
        assert_eq!(difference(None, at(&after, 1, 0)), NOTHING);
        assert!(difference(None, at(&after, 1, 3)).style);
    }

    #[test]
    fn a_cell_that_is_not_loaded_is_no_change_beside_an_empty_one() {
        let cells = row_of(&[Input::NotLoaded, Input::Empty, Input::Number(1.0)]);

        for (earlier, later, expected) in [
            (Some(0), 1, NOTHING),
            (Some(1), 0, NOTHING),
            (None, 0, NOTHING),
            (Some(0), 2, ADDED),
        ] {
            let before = earlier.map(|column| at(&cells, column, 0));
            assert_eq!(difference(before, at(&cells, later, 0)), expected);
        }
    }
}
