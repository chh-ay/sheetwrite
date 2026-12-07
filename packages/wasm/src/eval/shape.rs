//! The size of an array result, known before it is evaluated.

use super::matrix::EvalMatrix;
use crate::types::FormulaResult;

/// The rows and columns of an array result, and its cell count, which the
/// array shape limit has checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::eval) struct ArrayShape {
    pub(in crate::eval) rows: usize,
    pub(in crate::eval) cols: usize,
    pub(in crate::eval) cells: usize,
}

impl ArrayShape {
    /// The shape of a single value.
    pub(in crate::eval) const CELL: Self = Self {
        rows: 1,
        cols: 1,
        cells: 1,
    };

    /// `rows` by `cols`, or the error of an array too large to build.
    pub(in crate::eval) fn of(rows: usize, cols: usize) -> FormulaResult<Self> {
        let cells = EvalMatrix::validate_shape(rows, cols, 1, 0)?;
        Ok(Self { rows, cols, cells })
    }
}

/// The rows and columns of an array or an area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::eval) struct Extent {
    pub(in crate::eval) rows: usize,
    pub(in crate::eval) cols: usize,
}

impl Extent {
    /// The extent of a single value.
    pub(in crate::eval) const CELL: Self = Self { rows: 1, cols: 1 };
}
