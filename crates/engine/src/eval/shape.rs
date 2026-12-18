//! The size of an array result, known before it is evaluated.

use super::matrix::{EvalMatrix, SPILL_MAX_ROWS};
use crate::types::{FormulaError, FormulaResult};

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

    /// The rows and columns asked of SEQUENCE: Excel takes each from 1 to
    /// 1,048,576, the sheet's row count, and gives #VALUE! past it, before
    /// any array limit applies.
    pub(in crate::eval) fn requested(rows: i64, columns: i64) -> FormulaResult<Self> {
        let axis = |requested: i64| {
            usize::try_from(requested)
                .ok()
                .filter(|count| (1..=SPILL_MAX_ROWS).contains(count))
                .ok_or(FormulaError::Value)
        };
        Ok(Self {
            rows: axis(rows)?,
            columns: axis(columns)?,
        })
    }
}
