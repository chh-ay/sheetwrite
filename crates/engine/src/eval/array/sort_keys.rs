use std::cmp::Ordering;

use crate::calc::Ast;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sorting::{positions_by_number, sort_indices_by};
use crate::store::CellStore;
use crate::types::{FormulaError, FormulaResult, Value};

use super::super::lookup::{integer_arg, option_code};
use super::super::matrix::optional_ast;
use super::super::operators::Operand;
use super::super::value::{compare_sorted, number_from_value};
use super::super::{EvalAt, EvalPass};

/// `line` is a column when rows are sorted, a row when columns are.
pub(super) struct SortKey {
    pub(super) line: usize,
    pub(super) is_descending: bool,
}

/// The order of the items whose keys `values` holds, item after item. `descending`
/// has one entry for each key of an item.
#[inline(never)]
pub(in crate::eval) fn order_by_keys(values: &[&Value], descending: &[bool]) -> Vec<u32> {
    if let &[is_descending] = descending {
        if let Some(numbers) = numbers_only(values) {
            return positions_by_number(&numbers, is_descending);
        }

        let mut order: Vec<u32> = (0..u32_from_usize(values.len())).collect();
        sort_indices_by(&mut order, &mut |left, right| {
            compare_sorted(
                values[usize_from_u32(left)],
                values[usize_from_u32(right)],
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
            let ordering = compare_sorted(left_keys[key], right_keys[key], is_descending);
            if ordering.is_ne() {
                return ordering;
            }
        }

        Ordering::Equal
    });
    order
}

/// Whether a SORTBY order, 1 or -1 without its fraction, is the descending one.
pub(in crate::eval) fn is_descending_order(order: &Value) -> FormulaResult<bool> {
    let code = number_from_value(order)?.trunc();
    if code == 1.0 || code == -1.0 {
        Ok(code < 0.0)
    } else {
        Err(FormulaError::Value)
    }
}

fn numbers_only(values: &[&Value]) -> Option<Vec<f64>> {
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
    /// `lines` counts the rows or columns to choose from.
    pub(super) fn sort_keys(
        &self,
        arguments: &[Ast],
        lines: usize,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Vec<SortKey>, FormulaError> {
        // A single error is the result; an error inside an array is a wrong key.
        let mut operand = |index: usize| {
            let Some(ast) = optional_ast(arguments, index) else {
                return Ok(Operand::Scalar(Value::Number(1.0)));
            };

            match self.operator_operand(ast, at.sheet, pass, at.depth)? {
                Operand::Scalar(Value::Error(error)) => Err(error),
                values @ (Operand::Scalar(_) | Operand::Array(_)) => Ok(values),
            }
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
