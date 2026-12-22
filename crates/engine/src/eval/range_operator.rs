//! The range operator between references that are not the two ends of one
//! written range (`A1:A2:A3`, `A1:INDEX(B1:B9,3)`), and the trim references
//! (`A1:.B9`, `A1.:B9`, `A1.:.B9`).
//!
//! Both are references whose cells are known only during evaluation, as
//! OFFSET's are, so they take the same paths: formula cells resolve them
//! into plain references before evaluation (`resolve_spill_refs`), and
//! every reader of a reference resolves them where it meets one. Unlike
//! OFFSET they are not volatile: a formula depends on every cell either
//! can cover (`ReadSet`), so an edit there recalculates it.

use crate::calc::{Ast, TrimEdges};
use crate::convert::u32_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, ReadSet, KIND_EMPTY};

use super::argument::{Argument, Reference};
use super::matrix::{optional_ast, range_from_ast};
use super::range_view::RangeView;
use super::{range_union, sheet_envelopes, EvalAt, EvalPass};

/// The smallest range around `reads`, the reads of a range operator's
/// operands, on each sheet they touch: a formula with the operator depends
/// on it. Whatever the operands give at run time lies inside the cells they
/// read (`A1:INDEX(B1:B9,3)` covers `A1:B3`), and the operator covers every
/// cell between them, read or not.
pub(crate) fn read_envelopes(reads: &ReadSet) -> impl Iterator<Item = CellRange> {
    let cells = reads
        .cells
        .iter()
        .map(|cell| CellRange::new(cell.sheet, cell.row, cell.column, cell.row, cell.column));
    sheet_envelopes(cells.chain(reads.ranges.iter().copied())).into_iter()
}

/// `covered` grown to cover `range` too; `#VALUE!` when they lie on
/// different sheets, as Excel's range operator gives.
fn cover(covered: Option<CellRange>, range: CellRange) -> Result<CellRange, FormulaError> {
    match covered {
        None => Ok(range),
        Some(so_far) if so_far.sheet == range.sheet => Ok(range_union(so_far, range)),
        Some(_) => Err(FormulaError::Value),
    }
}

fn first_filled(
    positions: impl Iterator<Item = usize>,
    mut filled: impl FnMut(usize) -> Result<bool, FormulaError>,
) -> Result<Option<usize>, FormulaError> {
    for position in positions {
        if filled(position)? {
            return Ok(Some(position));
        }
    }
    Ok(None)
}

impl CellStore {
    /// The smallest range around the references that the range operator's
    /// `operands` give now, as Excel covers `A1:A2:A5` with `A1:A5`.
    pub(super) fn range_operator_range(
        &self,
        operands: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<CellRange, FormulaError> {
        let mut covered = None;
        for operand in operands {
            // A union as an operand counts as its bounding range.
            let reference = self.eval_argument(operand, at, pass).into_reference()?;
            for &area in reference.areas() {
                covered = Some(cover(covered, area)?);
            }
        }
        covered.ok_or(FormulaError::Value)
    }

    /// XLOOKUP whose return argument is the reference `returned`: its cell,
    /// row or column at the position where XLOOKUP finds its key, and what
    /// `if_not_found` gives when the key is missing. The return range must be
    /// as long as the lookup array, or as tall (as wide) for a lookup column
    /// (row), which gives a whole row (column) of it.
    pub(super) fn xlookup_reference(
        &self,
        arguments: &[Ast],
        returned: CellRange,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Argument {
        let found = match self.xlookup_position(arguments, at, pass) {
            Ok(found) => found,
            Err(error) => return Argument::error(error),
        };
        let rows = returned.row_end - returned.row_start + 1;
        let columns = returned.col_end - returned.col_start + 1;
        let length = u32_from_usize(found.len);
        // The wrong size is an error whether or not the key is there.
        if length != if found.down { rows } else { columns } {
            return Argument::error(FormulaError::Value);
        }
        let Some(position) = found.position else {
            return match optional_ast(arguments, 3) {
                Some(fallback) => self.eval_argument(fallback, at.deeper(), pass),
                None => Argument::error(FormulaError::Na),
            };
        };
        let offset = u32_from_usize(position);
        let range = if found.down {
            let row = returned.row_start + offset;
            CellRange::new(
                returned.sheet,
                row,
                returned.col_start,
                row,
                returned.col_end,
            )
        } else {
            let column = returned.col_start + offset;
            CellRange::new(
                returned.sheet,
                returned.row_start,
                column,
                returned.row_end,
                column,
            )
        };
        Argument::Reference(Reference::Range(range))
    }

    /// The range a trim reference covers now: its written range without the
    /// blank rows and columns at `edges`. Only an empty cell is blank; a
    /// formula is not, even one that returns "" (verified in Excel
    /// 16.0.20625, where TRIMRANGE trims such a cell and `:.` keeps it). A
    /// range without a value is `#REF!`, as in Excel.
    pub(super) fn trimmed_range(
        &self,
        arguments: &[Ast],
        edges: TrimEdges,
        sheet: SheetHandle,
    ) -> Result<CellRange, FormulaError> {
        let [written] = arguments else {
            return Err(FormulaError::Value);
        };
        // A written range is `#REF!` once an edit deleted it, or while its
        // sheet is not one of this workbook's.
        let range = range_from_ast(written, self.name_scope(sheet)).ok_or(FormulaError::Ref)?;
        // A range that starts past the sheet's cells has no value either.
        let view = RangeView::clipped(self, range, 0)?;
        let (rows, columns) = view.shape();
        let cells = &view.data.cells;
        let filled = |row: usize, column: usize| {
            let (sheet_row, sheet_col) = (view.row_start + row, view.col_start + column);
            if !cells.is_loaded(sheet_row, sheet_col) {
                return Err(FormulaError::Loading);
            }
            Ok(cells.kind_at(cells.index(sheet_row, sheet_col)) != KIND_EMPTY)
        };
        let row_filled = |row| first_filled(0..columns, |column| filled(row, column));
        let first_row = first_filled(0..rows, |row| Ok(row_filled(row)?.is_some()))?
            .ok_or(FormulaError::Ref)?;
        let last_row = first_filled(
            (first_row..rows).rev(),
            |row| Ok(row_filled(row)?.is_some()),
        )?
        .unwrap_or(first_row);
        let column_filled = |column| first_filled(first_row..=last_row, |row| filled(row, column));
        let first_col =
            first_filled(0..columns, |column| Ok(column_filled(column)?.is_some()))?.unwrap_or(0);
        let last_col = first_filled((first_col..columns).rev(), |column| {
            Ok(column_filled(column)?.is_some())
        })?
        .unwrap_or(first_col);

        let (leading, trailing) = (edges.leading(), edges.trailing());
        let pick = |trim: bool, offset: usize, written: u32, base: u32| {
            if trim {
                base + u32_from_usize(offset)
            } else {
                written
            }
        };
        Ok(CellRange::new(
            range.sheet,
            pick(leading, first_row, range.row_start, range.row_start),
            pick(leading, first_col, range.col_start, range.col_start),
            pick(trailing, last_row, range.row_end, range.row_start),
            pick(trailing, last_col, range.col_end, range.col_start),
        ))
    }
}
