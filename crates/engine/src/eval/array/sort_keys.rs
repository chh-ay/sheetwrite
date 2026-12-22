use crate::calc::Ast;
use crate::store::CellStore;
use crate::types::{FormulaError, Value};

use super::super::lookup::{integer_arg, option_code};
use super::super::matrix::optional_ast;
use super::super::operators::Operand;
use super::super::{EvalAt, EvalPass};

/// `line` is a column when rows are sorted, a row when columns are.
pub(super) struct SortKey {
    pub(super) line: usize,
    pub(super) is_descending: bool,
}

impl CellStore {
    /// `lines` counts the rows or columns to choose from.
    pub(super) fn sort_keys(
        &self,
        arguments: &[Ast],
        lines: usize,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Vec<SortKey>, FormulaError> {
        let mut operand = |index: usize| match optional_ast(arguments, index) {
            Some(ast) => self.operator_operand(ast, at.sheet, pass, at.depth),
            None => Ok(Operand::Scalar(Value::Number(1.0))),
        };
        // A single error is the result; an error inside an array is a wrong key.
        let mut keys = |index: usize| {
            let keys = operand(index)?;
            if let Operand::Scalar(Value::Error(error)) = keys {
                return Err(error);
            }
            Ok(keys)
        };
        let sort_index = keys(1)?;
        let sort_order = keys(2)?;
        let (index_rows, index_columns) = sort_index.shape();
        let positions = sort_index.values();
        let orders = sort_order.values();
        if index_rows.min(index_columns) != 1
            || (orders.len() != 1 && orders.len() != positions.len())
        {
            return Err(FormulaError::Value);
        }
        positions
            .iter()
            .enumerate()
            .map(|(index, position)| {
                let line = integer_arg(position)
                    .ok()
                    .and_then(|number| usize::try_from(number).ok())
                    .and_then(|number| number.checked_sub(1))
                    .filter(|&line| line < lines)
                    .ok_or(FormulaError::Value)?;
                let order = orders.get(index).or_else(|| orders.first());
                let is_descending = match order.map_or(Ok(1), option_code) {
                    Ok(1) => false,
                    Ok(-1) => true,
                    _ => return Err(FormulaError::Value),
                };
                Ok(SortKey {
                    line,
                    is_descending,
                })
            })
            .collect()
    }
}
