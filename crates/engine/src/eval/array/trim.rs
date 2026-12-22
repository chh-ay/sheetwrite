//! TRIMRANGE, and the references that TRIMRANGE, TAKE and DROP return: part
//! of a range stays a reference, so SUBTOTAL still sees its hidden rows.

use std::ops::Range;

use crate::calc::{Ast, Func};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, FormulaResult, Value};

use super::super::argument::ReferenceCall;
use super::super::lookup::integer_arg;
use super::super::matrix::{optional_ast, EvalMatrix};
use super::super::value::number_from_value;
use super::super::{EvalAt, EvalPass};
use super::{transformed_axis_bound, transformed_axis_start};

/// The rows or columns kept, as indexes.
type Span = Range<usize>;

/// TRIMRANGE trim mode bits; [`CellStore::eval_trim_range`] gives the modes.
const TRIM_LEADING: u8 = 1;
const TRIM_TRAILING: u8 = 2;
const TRIM_BOTH: u8 = TRIM_LEADING | TRIM_TRAILING;

impl CellStore {
    /// `TRIMRANGE(range, [trim_rows], [trim_cols])`: the range without its
    /// leading and trailing blank rows and columns. Each trim argument is 0
    /// (none), 1 (leading), 2 (trailing) or 3 (both, the default). A range
    /// with no value left is `#REF!`, as in Excel.
    #[inline(never)]
    pub(super) fn eval_trim_range(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        super::super::branches::check_stack(pass)?;
        if !(1..=3).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }

        let source = self.eval_array_matrix_arg(&arguments[0], sheet, pass, depth + 1)?;
        let (rows, columns) =
            self.trimmed_axes(arguments, &source, EvalAt::new(sheet, depth), pass)?;
        let mut values = Vec::new();

        values.try_reserve_exact((rows.end - rows.start) * (columns.end - columns.start))?;

        for row in rows.clone() {
            for column in columns.clone() {
                values.push(source.get(row, column).cloned().unwrap_or(Value::Blank));
            }
        }

        Ok(EvalMatrix::new(
            rows.end - rows.start,
            columns.end - columns.start,
            values,
        ))
    }

    /// The part of `source` that TRIMRANGE keeps, which stays a reference as
    /// in Excel.
    #[inline(never)]
    fn eval_trimmed_reference(
        &self,
        arguments: &[Ast],
        source: CellRange,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<CellRange> {
        if !(1..=3).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }
        let cells = self.eval_range_matrix(source, pass, at.depth + 1)?;
        let (rows, columns) = self.trimmed_axes(arguments, &cells, at, pass)?;
        Ok(CellRange::new(
            source.sheet,
            source.row_start + u32_from_usize(rows.start),
            source.col_start + u32_from_usize(columns.start),
            source.row_start + u32_from_usize(rows.end) - 1,
            source.col_start + u32_from_usize(columns.end) - 1,
        ))
    }

    /// [`Self::eval_trimmed_reference`], once the array family is resident.
    pub(in crate::eval) fn trim_reference(
        &self,
        arguments: &[Ast],
        source: CellRange,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<CellRange> {
        #[cfg(feature = "analysis")]
        if !crate::families::is_resident(crate::families::Module::Array) {
            return Err(FormulaError::Loading);
        }
        self.eval_trimmed_reference(arguments, source, at, pass)
    }

    /// The rows and columns of `source` that TRIMRANGE keeps, by its trim
    /// arguments.
    fn trimmed_axes(
        &self,
        arguments: &[Ast],
        source: &EvalMatrix,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<(Span, Span)> {
        let trim_rows = self.trim_mode(optional_ast(arguments, 1), at, pass)?;
        let trim_cols = self.trim_mode(optional_ast(arguments, 2), at, pass)?;
        let filled = |row: usize, column: usize| {
            !matches!(source.get(row, column), Some(Value::Blank) | None)
        };
        let filled_rows: Vec<usize> = (0..source.rows)
            .filter(|&row| (0..source.columns).any(|column| filled(row, column)))
            .collect();
        let filled_cols: Vec<usize> = (0..source.columns)
            .filter(|&column| (0..source.rows).any(|row| filled(row, column)))
            .collect();
        let (Some(&first_row), Some(&last_row)) = (filled_rows.first(), filled_rows.last()) else {
            return Err(FormulaError::Ref);
        };
        let (Some(&first_col), Some(&last_col)) = (filled_cols.first(), filled_cols.last()) else {
            return Err(FormulaError::Ref);
        };
        Ok((
            trimmed_span(source.rows, first_row, last_row, trim_rows),
            trimmed_span(source.columns, first_col, last_col, trim_cols),
        ))
    }

    /// A TRIMRANGE trim argument, truncated to a whole number. `#VALUE!` outside 0 to 3.
    fn trim_mode(
        &self,
        mode_arg: Option<&Ast>,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<u8, FormulaError> {
        let Some(argument) = mode_arg else {
            return Ok(TRIM_BOTH);
        };
        let mode =
            number_from_value(&self.eval_ast(argument, at.sheet, pass, at.depth + 1))?.trunc();

        if !(0.0..=f64::from(TRIM_BOTH)).contains(&mode) {
            return Err(FormulaError::Value);
        }

        Ok(mode as u8)
    }

    /// The part of `source` that `call`, a TAKE or a DROP, keeps. It stays a
    /// reference as in Excel.
    pub(in crate::eval) fn cut_reference(
        &self,
        call: ReferenceCall<'_>,
        source: CellRange,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<CellRange> {
        let ReferenceCall {
            func, arguments, ..
        } = call;
        let drop = func == Func::Drop;
        if !(2..=3).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }
        let mut kept = |index: usize, start: u32, end: u32| -> FormulaResult<(u32, u32)> {
            let size = usize_from_u32(end - start) + 1;
            let Some(count_arg) = optional_ast(arguments, index) else {
                return Ok((start, end));
            };
            let requested = i64::from(integer_arg(&self.scalar_array_arg(
                count_arg,
                at.sheet,
                pass,
                at.depth + 1,
            ))?);
            // DROP of no rows keeps the range whole (verified in Excel
            // 16.0.20625); TAKE of none is #CALC!.
            if drop && requested == 0 {
                return Ok((start, end));
            }
            let length = transformed_axis_bound(size, requested, drop)?;
            let first = start + u32_from_usize(transformed_axis_start(size, requested, drop));
            Ok((first, first + u32_from_usize(length) - 1))
        };
        let (row_start, row_end) = kept(1, source.row_start, source.row_end)?;
        let (col_start, col_end) = kept(2, source.col_start, source.col_end)?;
        Ok(CellRange::new(
            source.sheet,
            row_start,
            col_start,
            row_end,
            col_end,
        ))
    }
}

/// The rows or columns that TRIMRANGE keeps, as a range of indexes.
const fn trimmed_span(length: usize, first_filled: usize, last_filled: usize, mode: u8) -> Span {
    let start = if mode & TRIM_LEADING != 0 {
        first_filled
    } else {
        0
    };
    let end = if mode & TRIM_TRAILING != 0 {
        last_filled + 1
    } else {
        length
    };

    start..end
}
