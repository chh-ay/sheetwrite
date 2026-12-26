//! The cell and area references that A1 text parses into, before they become
//! formula nodes.

use super::{RangeFlags, RefFlags};

/// A cell reference such as `B12` or `$B$12`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CellRef {
    pub(crate) row: u32,
    pub(crate) column: u32,
    /// Which of the row and the column carry `$`.
    pub(crate) flags: RefFlags,
}

impl CellRef {
    /// The cell at `row` and `column`, from 0, with the `$` markers `flags`.
    pub(crate) const fn new(row: u32, column: u32, flags: RefFlags) -> Self {
        Self { row, column, flags }
    }
}

/// An area such as `A1:B2`, `A:C` or `1:3`, with its corners in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AreaRef {
    pub(crate) first_row: u32,
    pub(crate) first_column: u32,
    pub(crate) last_row: u32,
    pub(crate) last_column: u32,
    /// Which coordinates of each corner carry `$`.
    pub(crate) flags: RangeFlags,
}

impl AreaRef {
    /// Whether this is written with one cell, as `A1:A1`, which is one value
    /// like the cell. `A$1:A1` is none: it grows when it's filled.
    pub(crate) fn is_one_cell(&self) -> bool {
        self.first_row == self.last_row
            && self.first_column == self.last_column
            && self.flags.start == self.flags.end
    }
}
