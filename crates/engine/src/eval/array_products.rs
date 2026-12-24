//! `SUMPRODUCT` with calculated arrays, such as `SUMPRODUCT((A1:A9=1)*B1:B9)`,
//! multiplied block by block. Rows that are empty in one array cost nothing.

use super::areas::has_areas;
use super::cells::{Cells, ColumnRows, Rows, RowsOfColumn, Run};
use super::functions::repeated_sum;
use super::matrix::{written_range, EvalMatrix};
use super::shape::Extent;
use super::{produces_array_with, EvalAt, EvalPass};

use crate::calc::Ast;
use crate::cells::RawCells;
use crate::convert::{flush_subnormal, u32_from_usize};
use crate::families::{is_resident, Module};
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, Value, KIND_ERROR, KIND_NUMBER};

impl CellStore {
    /// `SUMPRODUCT` of `arguments` when each is a range or an array, or `None`
    /// for the general path.
    pub(super) fn sum_product_arrays(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalResult> {
        let names = self.name_scope(at.sheet);
        let is_read_whole = |argument: &Ast| {
            written_range(argument, names).is_some()
                || (!has_areas(argument, names)
                    && produces_array_with(argument, || pass.shapes(names)))
        };
        if arguments.is_empty() || !arguments.iter().all(is_read_whole) {
            return None;
        }
        if !is_resident(Module::Array) {
            return Some(Value::Error(FormulaError::Loading));
        }
        self.sum_product_array_family(arguments, at, pass)
    }

    #[inline(never)]
    fn sum_product_array_family(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalResult> {
        let names = self.name_scope(at.sheet);
        let mut arrays: Vec<EvalMatrix> = Vec::new();
        for argument in arguments {
            let found = match written_range(argument, names) {
                Some(range) => self.eval_range_matrix(range, pass, at.depth),
                None => self.eval_dynamic_array(argument, at.sheet, pass, at.depth)?,
            };
            let checked = found.and_then(|matrix| match first_error(matrix.cells()) {
                Some(error) => Err(error),
                None => Ok(matrix),
            });
            match checked {
                Ok(matrix) => arrays.push(matrix),
                Err(error) => return Some(Value::Error(error)),
            }
        }

        Some(match products_total(arrays.as_slice()) {
            Some(total) => Value::number(total),
            None => Value::Error(FormulaError::Value),
        })
    }
}

/// The first error of an array, row by row.
fn first_error(cells: &Cells<'_>) -> Option<FormulaError> {
    let error_of = |value: &Value| match value {
        Value::Error(error) => Some(*error),
        Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => None,
    };
    if let Some(values) = cells.short_values() {
        return values.iter().find_map(error_of);
    }

    let may_have_errors = |rows: RowsOfColumn<'_>| match rows {
        RowsOfColumn::Counting(_) => false,
        RowsOfColumn::Cells(ColumnRows::Same(value)) => error_of(value).is_some(),
        RowsOfColumn::Cells(ColumnRows::Each(values)) => {
            let RawCells { kinds, payloads } = values.raw();
            kinds.iter().zip(payloads).any(|(&kind, &payload)| {
                kind == KIND_ERROR || (kind == KIND_NUMBER && !f64::from_bits(payload).is_finite())
            })
        }
    };
    let columns = cells.size().columns;
    let has_errors = cells.runs().any(|run| {
        let differing = run.rows.distinct_columns().min(columns);
        (0..differing).any(|index| may_have_errors(run.rows.column(index)))
    });
    has_errors
        .then(|| {
            cells
                .written_out()
                .into_iter()
                .find_map(|value| error_of(&value))
        })
        .flatten()
}

/// The sum of the products of `arrays`, item by item, or `None` when their sizes
/// differ or they are single empty cells. It isn't finite when a product isn't.
fn products_total(arrays: &[EvalMatrix]) -> Option<f64> {
    let (first, others) = arrays.split_first()?;
    let size = first.cells().size();
    if others.iter().any(|other| other.cells().size() != size) {
        return None;
    }
    // An empty cell inside a larger range counts as 0 (both verified in Excel
    // 16.0.20625).
    if size == Extent::CELL && arrays.iter().any(|array| array.value(0, 0) == Value::Blank) {
        return None;
    }

    let mut lists: Vec<&[Value]> = Vec::with_capacity(arrays.len());
    lists.extend(
        arrays
            .iter()
            .map_while(|array| array.cells().short_values()),
    );
    if lists.len() == arrays.len() {
        return Some(short_total(lists.as_slice(), size.cells()));
    }

    let mut total = 0.0;
    let mut row = 0;
    while row < size.rows {
        let runs: Vec<Run<'_>> = arrays
            .iter()
            .map(|array| array.cells().run_from(row))
            .collect();
        let count = runs.as_slice().iter().map(|run| run.count).min()?;
        // `1E200*1E200*0` is #NUM!, so an empty row settles it only before two
        // numbers were multiplied.
        let mut deciding = runs.as_slice().iter().take(2);
        if !deciding.any(|run| matches!(run.rows, Rows::Empty)) {
            total = add_products(
                total,
                runs.as_slice(),
                Extent {
                    rows: count,
                    ..size
                },
            );
        }
        row += count;
    }
    Some(total)
}

fn short_total(lists: &[&[Value]], count: usize) -> f64 {
    let number_of = |value: &Value| match value {
        Value::Number(number) => *number,
        Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => 0.0,
    };
    let product_at = |index: usize| {
        let numbers = lists.iter().map(|values| number_of(&values[index]));
        numbers.product::<f64>()
    };
    (0..count).fold(0.0, |total, index| total + product_at(index))
}

/// `total` and the products of `size.rows` rows of each run, item by item: the
/// order decides how the sum rounds. The last column that differs stands for
/// those after it.
fn add_products(total: f64, runs: &[Run<'_>], size: Extent) -> f64 {
    let differing = runs
        .iter()
        .map(|run| run.rows.distinct_columns())
        .max()
        .map_or(1, |columns| columns.min(size.columns));
    let last = differing - 1;
    let mut factors: Vec<RowsOfColumn<'_>> = Vec::with_capacity(differing * runs.len());
    for column in 0..differing {
        factors.extend(runs.iter().map(|run| run.rows.column(column)));
    }
    let row_total = |before: f64, row: usize| {
        let products = factors
            .chunks_exact(runs.len())
            .map(|item| item.iter().map(|&rows| factor(rows, row)).product::<f64>());
        products.enumerate().fold(before, |sum, (column, product)| {
            let times = if column == last {
                size.columns - last
            } else {
                1
            };
            repeated_sum(sum, product, times)
        })
    };

    // The empty rest of a whole column adds a million times nothing.
    let is_one_row = |run: &Run<'_>| matches!(run.rows, Rows::Same(_) | Rows::Empty);
    if runs.iter().all(is_one_row) && row_total(0.0, 0) == 0.0 && row_total(1.0, 0) == 1.0 {
        return total;
    }
    (0..size.rows).fold(total, row_total)
}

/// The number at `row`. What isn't a number counts as 0.
#[inline]
fn factor(rows: RowsOfColumn<'_>, row: usize) -> f64 {
    match rows {
        RowsOfColumn::Cells(ColumnRows::Each(values)) => {
            let RawCells { kinds, payloads } = values.raw();
            if kinds[row] == KIND_NUMBER {
                flush_subnormal(f64::from_bits(payloads[row]))
            } else {
                0.0
            }
        }
        RowsOfColumn::Cells(ColumnRows::Same(Value::Number(number))) => *number,
        RowsOfColumn::Cells(ColumnRows::Same(_)) => 0.0,
        RowsOfColumn::Counting(first) => first + f64::from(u32_from_usize(row)),
    }
}
