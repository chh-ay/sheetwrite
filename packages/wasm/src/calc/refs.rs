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
