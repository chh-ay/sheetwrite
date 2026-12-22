//! The result of an array formula entered with Ctrl+Shift+Enter, fitted to the
//! area it fills.

use crate::calc::{array_size_of, Ast};
use crate::convert::usize_from_u32;
use crate::eval::matrix::EvalMatrix;
use crate::eval::{EvalAt, EvalPass};
use crate::store::CellStore;
use crate::types::{FormulaError, FormulaResult, Value};

impl CellStore {
    /// The values an array formula shows in its area. As in Excel, a result
    /// of one row, one column or one value repeats, a larger one is cut off,
    /// and the cells beyond it are `#N/A`. An error fills the whole area.
    pub(in crate::eval) fn eval_array_area(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<EvalMatrix> {
        let size = array_size_of(arguments).ok_or(FormulaError::Value)?;
        let (rows, columns) = (usize_from_u32(size.rows), usize_from_u32(size.columns));
        let cells = EvalMatrix::validate_shape(rows, columns, 2, 0)?;

        let expression = &arguments[0];
        let one_value = |value| EvalMatrix::new(1, 1, vec![value]);
        let result = match self.eval_dynamic_array(expression, at.sheet, pass, at.depth) {
            Some(Ok(matrix)) => matrix,
            // These two say that there is no result yet.
            Some(Err(error @ (FormulaError::Loading | FormulaError::Circular))) => {
                return Err(error);
            }
            Some(Err(error)) => one_value(Value::Error(error)),
            None => one_value(self.eval_ast(expression, at.sheet, pass, at.depth)),
        };
        if (result.rows, result.columns) == (rows, columns) {
            return Ok(result);
        }

        let mut values = Vec::with_capacity(cells);
        for row in 0..rows {
            for column in 0..columns {
                values.push(repeated_value(&result, row, column));
            }
        }
        Ok(EvalMatrix::new(rows, columns, values))
    }
}

/// The value of `result` at a cell of the area; a single row or column stands
/// for each one.
fn repeated_value(result: &EvalMatrix, row: usize, column: usize) -> Value {
    let source_row = if result.rows == 1 { 0 } else { row };
    let source_column = if result.columns == 1 { 0 } else { column };
    if source_row >= result.rows || source_column >= result.columns {
        return Value::Error(FormulaError::Na);
    }

    result.values[source_row * result.columns + source_column].clone()
}
