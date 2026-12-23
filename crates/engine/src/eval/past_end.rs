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
use super::value::number_from_value;
use super::{EvalAt, EvalPass};
use crate::calc::{Ast, Func};
use crate::store::CellStore;
use crate::types::{FormulaResult, Value};

/// Calculates the element of an operation at a row and column.
type ElementRule<'a> = dyn Fn(&[Operand], usize, usize) -> Option<Value> + 'a;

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
    /// The array with what it goes on with, if it does.
    #[inline]
    pub(super) fn with_past_end(self, past_end: Option<Rc<PastEnd>>) -> Self {
        match past_end {
            Some(rest) => self.going_on(rest),
            None => self,
        }
    }

    /// The array going on with `past_end`. It then holds two rows, or columns,
    /// where it goes on along them: a single one would repeat in an operation.
    #[cold]
    #[inline(never)]
    fn going_on(self, past_end: Rc<PastEnd>) -> Self {
        let held = self.held_extent();
        let least = Extent {
            rows: held.rows.max(past_end.extent.rows.min(2)),
            columns: held.columns.max(past_end.extent.columns.min(2)),
        };
        let mut matrix = if least == held {
            self
        } else {
            self.written_to(least, &past_end.rest)
        };
        if past_end.extent != matrix.held_extent() {
            matrix.past_end = Some(past_end);
        }
        matrix
    }

    pub(super) const fn held_extent(&self) -> Extent {
        Extent {
            rows: self.rows,
            columns: self.columns,
        }
    }

    /// The array as a function that takes a whole one reads it.
    #[inline]
    pub(super) fn settled(self) -> FormulaResult<Self> {
        if self.past_end.is_none() {
            return Ok(self);
        }

        self.with_listed_rest()
    }

    #[cold]
    #[inline(never)]
    fn with_listed_rest(mut self) -> FormulaResult<Self> {
        let past_end = match self.past_end.take() {
            Some(past_end) if past_end.is_listed => past_end,
            _ => return Ok(self),
        };

        let Extent { rows, columns } = past_end.extent;
        Self::validate_shape(rows, columns, 1, 0)?;
        Ok(self.written_to(past_end.extent, &past_end.rest))
    }

    /// The array with the cells up to `extent`, those past the held ones from
    /// `rest`.
    fn written_to(mut self, extent: Extent, rest: &Rest) -> Self {
        let first = match self.values.first() {
            Some(Value::Number(first)) => *first,
            _ => 1.0,
        };
        let held = self.held_extent();
        let mut held_values = std::mem::take(&mut self.values).into_iter();
        let mut values = Vec::with_capacity(extent.cells());
        for row in 0..extent.rows {
            for column in 0..extent.columns {
                let is_held = row < held.rows && column < held.columns;
                let value = match rest {
                    _ if is_held => held_values.next().unwrap_or(Value::Blank),
                    Rest::Same(value) => value.clone(),
                    Rest::Counting => Value::Number(first + values.len() as f64),
                };
                values.push(value);
            }
        }

        Self::new(extent.rows, extent.columns, values)
    }

    /// The element past the held ones at `row`, `column`. A list that counts on
    /// has none here: it is written out before an operation reads its numbers.
    #[cold]
    pub(super) fn element_past(&self, row: usize, column: usize) -> Option<&Value> {
        let past_end = self.past_end.as_deref()?;
        match &past_end.rest {
            Rest::Same(value) if row < past_end.extent.rows && column < past_end.extent.columns => {
                Some(value)
            }
            Rest::Same(_) | Rest::Counting => None,
        }
    }
}

impl CellStore {
    /// An array argument of a function that adds its values up or takes the
    /// largest or smallest. Such a call reads a rest of equal values from one
    /// of them, and from none when they add 0, so `SUMPRODUCT((A:A=4)*ROW(A:A))`
    /// writes no million zeros.
    #[inline(never)]
    pub(super) fn eval_folded_array(
        &self,
        call: (Func, usize),
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<FormulaResult<EvalMatrix>> {
        let adds = matches!(call, (Func::Sum, _) | (Func::SumProduct, 1));
        let compares = matches!(call, (Func::Max | Func::Min, _));
        if !adds && !compares {
            return self.eval_dynamic_array(argument, at.sheet, pass, at.depth);
        }

        self.eval_array::<Operand>(argument, at.sheet, pass, at.depth)
            .map(|operand| {
                let mut matrix = operand?.into_matrix();
                let rest = match matrix.past_end.as_deref() {
                    Some(PastEnd {
                        rest: Rest::Same(value),
                        is_listed: true,
                        ..
                    }) => value.clone(),
                    _ => return matrix.settled(),
                };

                if compares || matches!(rest, Value::Error(_)) {
                    let mut values = std::mem::take(&mut matrix.values);
                    values.push(rest);
                    Ok(EvalMatrix::new(values.len(), 1, values))
                } else if number_from_value(&rest) == Ok(0.0) {
                    matrix.past_end = None;
                    Ok(matrix)
                } else {
                    matrix.settled()
                }
            })
    }
}

/// Whether every element of `operand` past `held` is the same value, up to
/// `extent`, or the numbers of a list that holds as many cells.
fn goes_on(operand: &Operand, held: Extent, extent: Extent) -> bool {
    match operand {
        Operand::Scalar(_) => true,
        Operand::Array(matrix) => match matrix.past_end.as_deref() {
            Some(past_end) => {
                past_end.extent == extent
                    && (matches!(past_end.rest, Rest::Same(_)) || matrix.held_extent() == held)
            }
            None => matrix.held_extent() == Extent::CELL,
        },
    }
}

/// The rest of the array that an element-wise operation gives. `element`
/// calculates the element at a row and column past the held ones, where
/// [`Operand::at`] gives `None` for a list, whose numbers differ from row to
/// row. It gives `None` when it needs one of those. Then the lists among
/// `operands` are written out in place.
#[inline]
pub(super) fn rest_of_result(
    operands: &mut [Operand],
    element: &ElementRule<'_>,
) -> FormulaResult<Option<Rc<PastEnd>>> {
    let ends_here = |operand: &Operand| match operand {
        Operand::Array(matrix) => matrix.past_end.is_none(),
        Operand::Scalar(_) => true,
    };
    if operands.iter().all(ends_here) {
        return Ok(None);
    }

    combined_rest(operands, element)
}

/// As [`rest_of_result`], of operands of which one goes on past its end.
#[cold]
#[inline(never)]
fn combined_rest(
    operands: &mut [Operand],
    element: &ElementRule<'_>,
) -> FormulaResult<Option<Rc<PastEnd>>> {
    let arrays = || {
        operands.iter().filter_map(|operand| match operand {
            Operand::Array(matrix) => Some(matrix),
            Operand::Scalar(_) => None,
        })
    };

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
            .map_or_else(|| matrix.held_extent(), |past_end| past_end.extent)
    }));
    let is_listed = arrays().any(|matrix| {
        matrix
            .past_end
            .as_ref()
            .is_some_and(|past_end| past_end.is_listed)
    });

    if operands
        .iter()
        .all(|operand| goes_on(operand, held, extent))
    {
        let (row, column) = if extent.rows > held.rows {
            (held.rows, 0)
        } else {
            (0, held.columns)
        };
        if let Some(value) = element(operands, row, column) {
            return Ok(Some(Rc::new(PastEnd {
                extent,
                rest: Rest::Same(value),
                is_listed,
            })));
        }
    }

    if is_listed {
        write_out_lists(operands)?;
    }
    Ok(None)
}

/// The operands with the lists among them written out in place.
fn write_out_lists(operands: &mut [Operand]) -> FormulaResult<()> {
    for operand in operands {
        let Operand::Array(matrix) = operand else {
            continue;
        };
        if matrix.past_end.as_ref().is_some_and(|rest| rest.is_listed) {
            let list = std::mem::replace(matrix, EvalMatrix::new(0, 0, Vec::new()));
            *matrix = list.settled()?;
        }
    }

    Ok(())
}
