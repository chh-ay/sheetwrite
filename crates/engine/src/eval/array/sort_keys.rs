use std::cmp::Ordering;

use crate::calc::Ast;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sorting::{positions_by_number, sort_indices_by};
use crate::store::CellStore;
use crate::types::{FormulaError, FormulaResult, Value};

use super::super::almost_whole::position_from;
use super::super::argument::Argument;
use super::super::matrix::optional_ast;
use super::super::operators::Operand;
use super::super::reference_list::may_be_reference_list;
use super::super::value::compare_sorted;
use super::super::{EvalAt, EvalPass};

/// `line` is a column when rows are sorted, a row when columns are.
pub(super) struct SortKey {
    pub(super) line: usize,
    pub(super) is_descending: bool,
}

/// The order of the items whose keys `values` holds, item after item. `descending`
/// has one entry for each key of an item.
#[inline(never)]
pub(in crate::eval) fn order_by_keys(values: &[Value], descending: &[bool]) -> Vec<u32> {
    if let &[is_descending] = descending {
        if let Some(numbers) = numbers_only(values) {
            return positions_by_number(&numbers, is_descending);
        }

        let mut order: Vec<u32> = (0..u32_from_usize(values.len())).collect();
        sort_indices_by(&mut order, &mut |left, right| {
            compare_sorted(
                &values[usize_from_u32(left)],
                &values[usize_from_u32(right)],
                is_descending,
            )
        });

        return order;
    }

    let items = values.len().checked_div(descending.len()).unwrap_or(0);
    let mut order: Vec<u32> = (0..u32_from_usize(items)).collect();
    sort_indices_by(&mut order, &mut |left, right| {
        let left_keys = &values[usize_from_u32(left) * descending.len()..];
        let right_keys = &values[usize_from_u32(right) * descending.len()..];
        for (key, &is_descending) in descending.iter().enumerate() {
            let ordering = compare_sorted(&left_keys[key], &right_keys[key], is_descending);
            if ordering.is_ne() {
                return ordering;
            }
        }

        Ordering::Equal
    });
    order
}

fn numbers_only(values: &[Value]) -> Option<Vec<f64>> {
    values
        .iter()
        .map(|value| {
            if let Value::Number(number) = value {
                Some(*number)
            } else {
                None
            }
        })
        .collect()
}

impl CellStore {
    /// The columns to sort by, or their orders. A single error is the result; an error
    /// inside an array is a wrong key.
    fn sort_operand(
        &self,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<Operand> {
        if may_be_reference_list(argument, pass.shapes(self.name_scope(at.sheet))) {
            let keys = match self.eval_argument(argument, at.deeper(), pass) {
                Argument::References(list) => self.first_cells(&list, at, pass),
                other @ (Argument::Reference(_) | Argument::Array(_) | Argument::Value(_)) => {
                    self.argument_matrix(other, at, pass)?
                }
            };
            return Ok(Operand::Array(keys));
        }

        match self.operator_operand(argument, at.sheet, pass, at.depth)? {
            Operand::Scalar(Value::Error(error)) => Err(error),
            values @ (Operand::Scalar(_) | Operand::Array(_)) => Ok(values),
        }
    }

    /// `lines` counts the rows or columns to choose from.
    pub(super) fn sort_keys(
        &self,
        arguments: &[Ast],
        lines: usize,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Vec<SortKey>, FormulaError> {
        if arguments.len() == 1 {
            return Ok(vec![SortKey {
                line: 0,
                is_descending: false,
            }]);
        }

        let mut operand = |index: usize| {
            let Some(ast) = optional_ast(arguments, index) else {
                return Ok(Operand::Scalar(Value::Number(1.0)));
            };

            self.sort_operand(ast, at, pass)
        };

        let sort_index = operand(1)?;
        let sort_order = operand(2)?;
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
                let line = position_from(position)
                    .ok()
                    .and_then(|number| usize::try_from(number).ok())
                    .and_then(|number| number.checked_sub(1))
                    .filter(|&line| line < lines)
                    .ok_or(FormulaError::Value)?;
                let order = orders.get(index).or_else(|| orders.first());
                let is_descending = match order.map_or(Ok(1), position_from) {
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
