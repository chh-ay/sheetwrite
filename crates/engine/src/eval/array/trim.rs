//! TRIMRANGE, and the references that TRIMRANGE, TAKE and DROP return: part
//! of a range stays a reference, so SUBTOTAL still sees its hidden rows.

use std::ops::{Range, RangeInclusive};

use crate::calc::{Ast, Func};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, FormulaResult, Value};

use super::super::argument::{Reference, ReferenceCall};
use super::super::matrix::{optional_ast, EvalMatrix};
use super::super::range_view::ValueRows;
use super::super::shape::Extent;
use super::super::value::number_from_value;
use super::super::{EvalAt, EvalPass};
use super::Cut;

type Span = Range<usize>;

/// The bits of a trim argument.
const TRIM_LEADING: u8 = 1;
const TRIM_TRAILING: u8 = 2;
const TRIM_BOTH: u8 = TRIM_LEADING | TRIM_TRAILING;

impl CellStore {
    /// A range with no value left is `#REF!`.
    #[inline(never)]
    pub(in crate::eval) fn eval_trim_range(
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
        let (rows, columns) = self.trimmed_axes(
            arguments,
            source.size(),
            &source,
            EvalAt::new(sheet, depth),
            pass,
        )?;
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

        let cells = self.stored_range_matrix(source, pass, at.depth + 1)?;
        let size = Extent::written(source);
        let (rows, columns) = self.trimmed_axes(arguments, size, &cells, at, pass)?;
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
        if !crate::families::is_resident(crate::families::Module::Array) {
            return Err(FormulaError::Loading);
        }

        self.eval_trimmed_reference(arguments, source, at, pass)
    }

    fn trimmed_axes(
        &self,
        arguments: &[Ast],
        size: Extent,
        cells: &EvalMatrix,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<(Span, Span)> {
        let (trim_rows, trim_cols) = self.trim_modes(arguments, at, pass)?;
        let filled = FilledAxes::of(cells.rows, cells.columns, |row, column| {
            cells.get(row, column)
        })?;

        Ok((
            trimmed_span(size.rows, &filled.rows, trim_rows),
            trimmed_span(size.columns, &filled.columns, trim_cols),
        ))
    }

    fn trim_modes(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<(u8, u8)> {
        Ok((
            self.trim_mode(optional_ast(arguments, 1), at, pass)?,
            self.trim_mode(optional_ast(arguments, 2), at, pass)?,
        ))
    }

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

    /// The part of `source` that `call`, a TAKE or a DROP, keeps.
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
        let cut = Cut::of(func);
        if !(2..=3).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }

        let mut kept = |index: usize, start: u32, end: u32| -> FormulaResult<(u32, u32)> {
            let count = self.cut_count(optional_ast(arguments, index), at, pass)?;
            let kept = cut.kept(usize_from_u32(end - start) + 1, count)?;
            Ok((
                start + u32_from_usize(kept.start),
                start + u32_from_usize(kept.end) - 1,
            ))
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

fn trimmed_span(length: usize, filled: &RangeInclusive<usize>, mode: u8) -> Span {
    let end = if mode & TRIM_TRAILING != 0 {
        filled.end() + 1
    } else {
        length
    };

    trimmed_start(filled, mode)..end
}

const fn trimmed_start(filled: &RangeInclusive<usize>, mode: u8) -> usize {
    if mode & TRIM_LEADING != 0 {
        *filled.start()
    } else {
        0
    }
}

/// The first to the last row and column that hold a value.
struct FilledAxes {
    rows: RangeInclusive<usize>,
    columns: RangeInclusive<usize>,
}

impl FilledAxes {
    /// `#REF!` when no cell holds a value.
    fn of<'a>(
        rows: usize,
        columns: usize,
        value: impl Fn(usize, usize) -> Option<&'a Value>,
    ) -> FormulaResult<Self> {
        let is_filled =
            |row: usize, column: usize| !matches!(value(row, column), Some(Value::Blank) | None);
        let has_value_in_row = |&row: &usize| (0..columns).any(|column| is_filled(row, column));
        let has_value_in_column = |&column: &usize| (0..rows).any(|row| is_filled(row, column));

        let ends = |first: Option<usize>, last: Option<usize>| {
            first
                .zip(last)
                .map(|(start, end)| start..=end)
                .ok_or(FormulaError::Ref)
        };
        Ok(Self {
            rows: ends(
                (0..rows).find(has_value_in_row),
                (0..rows).rfind(has_value_in_row),
            )?,
            columns: ends(
                (0..columns).find(has_value_in_column),
                (0..columns).rfind(has_value_in_column),
            )?,
        })
    }
}

enum Selecting {
    Counted(Cut),
    Trimmed(FormulaResult<FilledAxes>),
}

/// The source of a TAKE, DROP or TRIMRANGE with a list of counts, read once.
/// Each element then only works out where its result begins.
pub(in crate::eval) struct ListedSource {
    extent: Extent,
    /// `None` for a reference: an element cannot hold a part of it.
    cells: Option<ValueRows>,
    selecting: Selecting,
}

impl CellStore {
    pub(in crate::eval) fn listed_source(
        &self,
        func: Func,
        source: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<ListedSource> {
        if self.gives_reference(source, at, pass) {
            return self.listed_reference(func, source, at, pass);
        }

        let cells = self.eval_rows_arg(source, at.sheet, pass, at.depth + 1)?;
        let extent = cells.extent();
        let selecting = if func == Func::TrimRange {
            let reader = cells.reader();
            Selecting::Trimmed(FilledAxes::of(
                extent.rows,
                extent.columns,
                |row, column| reader.value(row, column),
            ))
        } else {
            Selecting::Counted(Cut::of(func))
        };

        Ok(ListedSource {
            extent,
            cells: Some(cells),
            selecting,
        })
    }

    fn listed_reference(
        &self,
        func: Func,
        source: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<ListedSource> {
        let Reference::Range(range) = self
            .eval_argument(source, at.deeper(), pass)
            .into_reference()?
        else {
            return Err(FormulaError::Value);
        };

        let selecting = if func == Func::TrimRange {
            let cells = self.stored_range_matrix(range, pass, at.depth + 1)?;
            Selecting::Trimmed(FilledAxes::of(cells.rows, cells.columns, |row, column| {
                cells.get(row, column)
            }))
        } else {
            Selecting::Counted(Cut::of(func))
        };

        Ok(ListedSource {
            extent: Extent {
                rows: usize_from_u32(range.row_end - range.row_start) + 1,
                columns: usize_from_u32(range.col_end - range.col_start) + 1,
            },
            cells: None,
            selecting,
        })
    }

    /// The first value that the call with `arguments` returns of `source`.
    pub(in crate::eval) fn first_of_listed(
        &self,
        source: &ListedSource,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<Value> {
        if arguments.len() > 3 {
            return Err(FormulaError::Value);
        }

        let Extent { rows, columns } = source.extent;
        let (row, column) = match &source.selecting {
            Selecting::Counted(cut) => {
                let row_count = self.cut_count(optional_ast(arguments, 1), at, pass)?;
                let column_count = self.cut_count(optional_ast(arguments, 2), at, pass)?;
                (
                    cut.kept(rows, row_count)?.start,
                    cut.kept(columns, column_count)?.start,
                )
            }
            Selecting::Trimmed(filled) => {
                let (trim_rows, trim_cols) = self.trim_modes(arguments, at, pass)?;
                let axes = filled.as_ref().map_err(|&error| error)?;
                (
                    trimmed_start(&axes.rows, trim_rows),
                    trimmed_start(&axes.columns, trim_cols),
                )
            }
        };

        let cells = source.cells.as_ref().ok_or(FormulaError::Value)?;
        Ok(cells
            .reader()
            .value(row, column)
            .cloned()
            .unwrap_or(Value::Blank))
    }
}
