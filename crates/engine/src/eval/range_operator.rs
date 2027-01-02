//! The range operator between references that are not the two ends of one written range
//! (`A1:INDEX(B1:B9,3)`), and the trim references (`A1:.B9`, `A1.:B9`, `A1.:.B9`). Their cells are
//! known only during evaluation, as OFFSET's are, so they take the same paths. Unlike OFFSET they
//! are not volatile: a formula depends on every cell either can cover (`ReadSet`).

use crate::calc::{Ast, TrimEdges};
use crate::convert::u32_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, ReadSet, KIND_EMPTY};

use super::argument::{Argument, Reference};
use super::matrix::{optional_ast, range_from_ast};
use super::range_view::RangeView;
use super::{not_loaded, range_union, sheet_envelopes, EvalAt, EvalPass};

/// The smallest range around `reads` on each sheet they touch: a formula with the operator depends
/// on it, as the operator covers every cell between its operands, read or not.
pub(crate) fn read_envelopes(reads: &ReadSet) -> impl Iterator<Item = CellRange> {
    let cells = reads.cells.iter().map(|&cell| CellRange::of_cell(cell));
    sheet_envelopes(cells.chain(reads.ranges.iter().copied())).into_iter()
}

/// Gives `#VALUE!` when they lie on different sheets, as Excel's range operator does.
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
            for area in reference.areas() {
                covered = Some(cover(covered, area.in_place()?)?);
            }
        }
        covered.ok_or(FormulaError::Value)
    }

    /// XLOOKUP whose return argument is the reference `returned`.
    pub(super) fn xlookup_reference(
        &self,
        arguments: &[Ast],
        returned: CellRange,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Argument {
        match self.xlookup_cells(arguments, returned, at, pass) {
            Ok(Some(range)) => Argument::Reference(Reference::Range(range)),
            Ok(None) => match optional_ast(arguments, 3) {
                Some(fallback) => self.eval_argument(fallback, at.deeper(), pass),
                None => Argument::error(FormulaError::Na),
            },
            Err(error) => Argument::error(error),
        }
    }

    /// The cells of `returned` that XLOOKUP gives, none for a missing key. Reads none of
    /// them.
    pub(super) fn xlookup_cells(
        &self,
        arguments: &[Ast],
        returned: CellRange,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Option<CellRange>, FormulaError> {
        let found = self.xlookup_position(arguments, at, pass)?;
        let rows = (returned.row_end - returned.row_start) as usize + 1;
        let columns = (returned.col_end - returned.col_start) as usize + 1;
        let found_block = found.block(rows, columns)?;
        Ok(found_block.map(|block| {
            CellRange::new(
                returned.sheet,
                returned.row_start + u32_from_usize(block.rows.start),
                returned.col_start + u32_from_usize(block.columns.start),
                returned.row_start + u32_from_usize(block.rows.end - 1),
                returned.col_start + u32_from_usize(block.columns.end - 1),
            )
        }))
    }

    /// Only an empty cell is blank; a formula is not, even one that returns "" (verified in Excel
    /// 16.0.20625, where TRIMRANGE trims such a cell and `:.` keeps it). A range without a value is
    /// `#REF!`, as in Excel.
    pub(super) fn trimmed_range(
        &self,
        arguments: &[Ast],
        edges: TrimEdges,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
    ) -> Result<CellRange, FormulaError> {
        let [written] = arguments else {
            return Err(FormulaError::Value);
        };
        // The range was deleted by an edit, or lies on a sheet that is not one of this workbook's.
        let range = range_from_ast(written, self.name_scope(sheet)).ok_or(FormulaError::Ref)?;
        let view = RangeView::clipped(self, range, 0)?;
        if view.is_past_edge {
            return Err(FormulaError::Ref);
        }

        let (rows, columns) = view.shape();
        let cells = &view.data.cells;
        let mut filled = |row: usize, column: usize| {
            let (sheet_row, sheet_col) = (view.row_start + row, view.col_start + column);
            if !cells.is_loaded(sheet_row, sheet_col) {
                return Err(not_loaded::unread_cell());
            }
            // A spill can still fill or empty the cell, so asking for it is a read.
            if self.waits_for_filler(range.sheet, sheet_row, sheet_col, pass) {
                return Ok(false);
            }
            let index = cells.index(sheet_row, sheet_col);
            Ok(cells.source_kind_at(index) != KIND_EMPTY
                || pass.spilled_value(cells.calculated_cell_at(index)).0 != KIND_EMPTY)
        };
        let mut row_filled = |row| first_filled(0..columns, |column| filled(row, column));
        let first_row = first_filled(0..rows, |row| Ok(row_filled(row)?.is_some()))?
            .ok_or(FormulaError::Ref)?;
        let last_row = first_filled(
            (first_row..rows).rev(),
            |row| Ok(row_filled(row)?.is_some()),
        )?
        .unwrap_or(first_row);
        let mut column_filled =
            |column| first_filled(first_row..=last_row, |row| filled(row, column));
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
