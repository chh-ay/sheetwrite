//! The size of an array result, known before it is evaluated.

use super::matrix::EvalMatrix;
use crate::types::FormulaResult;

/// The rows and columns of an array result, and its cell count, which the
/// array shape limit has checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::eval) struct ArrayShape {
    pub(in crate::eval) rows: usize,
    pub(in crate::eval) columns: usize,
    pub(in crate::eval) cells: usize,
}

impl ArrayShape {
    /// The shape of a single value.
    pub(in crate::eval) const CELL: Self = Self {
        rows: 1,
        columns: 1,
        cells: 1,
    };

    /// `rows` by `columns`, or the error of an array too large to build.
    pub(in crate::eval) fn of(rows: usize, columns: usize) -> FormulaResult<Self> {
        let cells = EvalMatrix::validate_shape(rows, columns, 1, 0)?;
        Ok(Self {
            rows,
            columns,
            cells,
        })
    }
}

/// The rows and columns of an array or an area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::eval) struct Extent {
    pub(in crate::eval) rows: usize,
    pub(in crate::eval) columns: usize,
}

impl Extent {
    /// The extent of a single value.
    pub(in crate::eval) const CELL: Self = Self {
        rows: 1,
        columns: 1,
    };
}
