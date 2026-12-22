//! What an array goes on with past the cells it holds.
//!
//! Reading `A1:A1000` stops at the sheet's last row, while `ROW(A1:A1000)`
//! numbers all 1000. Both hold the rows inside the sheet and know the rest:
//! empty cells, or the numbers that follow. An operator or a branch function
//! that pairs them works out the rest too, so `(A:A=4)*ROW(A:A)` builds no list
//! of a million rows to find that all of them are 0.
//!
//! A function that takes a whole array gets it from [`EvalMatrix::settled`]:
//! written out when a ROW or COLUMN list is part of it, and otherwise the held
//! cells alone.

use std::rc::Rc;

use super::matrix::EvalMatrix;
use super::operators::Operand;
use super::shape::Extent;
use crate::types::{FormulaResult, Value};

#[derive(Clone, Debug)]
pub(crate) enum Rest {
    /// The same value in every cell.
    Same(Value),
    /// The numbers that follow the held ones, as in a ROW or COLUMN list.
    Counting,
}

#[derive(Clone, Debug)]
pub(crate) struct PastEnd {
    /// The extent of the array with its rest.
    pub(super) extent: Extent,
    pub(super) rest: Rest,
    /// Whether the array has these cells for every reader, because a ROW or
    /// COLUMN list is part of it.
    pub(super) is_listed: bool,
}

impl EvalMatrix {
    pub(super) fn with_past_end(mut self, past_end: Option<Rc<PastEnd>>) -> Self {
        self.past_end = past_end.filter(|past_end| past_end.extent != self.held_extent());
        self
    }

    pub(super) const fn held_extent(&self) -> Extent {
        Extent {
            rows: self.rows,
            columns: self.columns,
        }
    }

    /// The array as a function that takes a whole one reads it.
    pub(super) fn settled(mut self) -> FormulaResult<Self> {
        let Some(past_end) = self.past_end.take() else {
            return Ok(self);
        };
        if !past_end.is_listed {
            return Ok(self);
        }

        let Extent { rows, columns } = past_end.extent;
        let cells = Self::validate_shape(rows, columns, 1, 0)?;
        let first = match self.values.first() {
            Some(Value::Number(first)) => *first,
            _ => 1.0,
        };
        let held = self.held_extent();
        let mut held_values = std::mem::take(&mut self.values).into_iter();
        let mut values = Vec::with_capacity(cells);
        for row in 0..rows {
            for column in 0..columns {
                let is_held = row < held.rows && column < held.columns;
                let value = match &past_end.rest {
                    _ if is_held => held_values.next().unwrap_or(Value::Blank),
                    Rest::Same(value) => value.clone(),
                    Rest::Counting => Value::Number(first + values.len() as f64),
                };
                values.push(value);
            }
        }

        Ok(Self::new(rows, columns, values))
    }
}

impl PastEnd {
    /// The element of `matrix` at `row`, `column` of a broadcast shape, held or
    /// not. A list that counts on has been written out before it is read here.
    pub(super) fn element<'a>(
        &'a self,
        matrix: &'a EvalMatrix,
        row: usize,
        column: usize,
    ) -> Option<&'a Value> {
        let row = if self.extent.rows == 1 { 0 } else { row };
        let column = if self.extent.columns == 1 { 0 } else { column };
        matrix.get(row, column).or(match &self.rest {
            Rest::Same(value) if row < self.extent.rows && column < self.extent.columns => {
                Some(value)
            }
            Rest::Same(_) | Rest::Counting => None,
        })
    }
}

/// How an operand goes on, for an operation over a common extent.
enum Going<'a> {
    On(&'a Value),
    Counting,
    /// It ends, or its values differ.
    Unknown,
}

fn going(operand: &Operand, extent: Extent) -> Going<'_> {
    match operand {
        Operand::Scalar(value) => Going::On(value),
        Operand::Array(matrix) => match matrix.past_end.as_deref() {
            Some(past_end) if past_end.extent == extent => match &past_end.rest {
                Rest::Same(value) => Going::On(value),
                Rest::Counting => Going::Counting,
            },
            None if matrix.held_extent() == Extent::CELL => {
                matrix.values.first().map_or(Going::Unknown, Going::On)
            }
            _ => Going::Unknown,
        },
    }
}

/// The rest of the array that an element-wise operation gives. `element`
/// calculates one element from the values the operands go on with, `None` for
/// numbers that differ from row to row, and gives `None` when it needs those.
/// Then the lists among `operands` are written out in place.
pub(super) fn rest_of_result(
    operands: &mut [Operand],
    element: impl FnOnce(&[Option<&Value>]) -> Option<Value>,
) -> FormulaResult<Option<Rc<PastEnd>>> {
    let arrays = || {
        operands.iter().filter_map(|operand| match operand {
            Operand::Array(matrix) => Some(matrix),
            Operand::Scalar(_) => None,
        })
    };
    if arrays().all(|matrix| matrix.past_end.is_none()) {
        return Ok(None);
    }

    let common = |extents: &mut dyn Iterator<Item = Extent>| {
        extents.fold(Extent::CELL, |common, extent| Extent {
            rows: common.rows.max(extent.rows),
            columns: common.columns.max(extent.columns),
        })
    };
    let held = common(&mut arrays().map(EvalMatrix::held_extent));
    let extent = common(&mut arrays().map(|matrix| {
        matrix
            .past_end
            .as_ref()
            .map_or(matrix.held_extent(), |past_end| past_end.extent)
    }));
    let is_listed = arrays().any(|matrix| {
        matrix
            .past_end
            .as_ref()
            .is_some_and(|past_end| past_end.is_listed)
    });

    let rest: Option<Vec<Option<&Value>>> = operands
        .iter()
        .map(|operand| match (going(operand, extent), operand) {
            (Going::On(value), _) => Some(Some(value)),
            // The held cells are calculated from held numbers only.
            (Going::Counting, Operand::Array(list)) if list.held_extent() == held => Some(None),
            (Going::Counting | Going::Unknown, _) => None,
        })
        .collect();
    if let Some(value) = rest.and_then(|values| element(&values)) {
        return Ok(Some(Rc::new(PastEnd {
            extent,
            rest: Rest::Same(value),
            is_listed,
        })));
    }

    if is_listed {
        for operand in operands {
            if let Operand::Array(matrix) = operand {
                if matrix
                    .past_end
                    .as_ref()
                    .is_some_and(|past_end| past_end.is_listed)
                {
                    let list = std::mem::replace(matrix, EvalMatrix::new(0, 0, Vec::new()));
                    *matrix = list.settled()?;
                }
            }
        }
    }
    Ok(None)
}
