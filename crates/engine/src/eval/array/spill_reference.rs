//! Spill references: the range `A1#` reads.

use crate::calc::{Ast, RangeFlags, SheetRef};
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::cell_key;

use crate::eval::place::placed_cell;
use crate::eval::{EvalAt, EvalPass};

impl CellStore {
    /// The range that the anchor of `A1#` spills into now: the anchor alone
    /// when its formula spills nothing, and `#REF!` when it holds no formula
    /// (verified in Excel 16.0.20625).
    pub(in crate::eval) fn spill_reference(
        &self,
        arguments: &[Ast],
        formula_sheet: SheetHandle,
    ) -> Ast {
        let (sheet, row, column) = match arguments {
            [Ast::Cell(row, column, flags)] => {
                let (placed_row, placed_col) = placed_cell(*row, *column, *flags);
                (formula_sheet, placed_row, placed_col)
            }
            [Ast::AbsCell(sheet, row, column, flags)] => {
                let (placed_row, placed_col) = placed_cell(*row, *column, *flags);
                (sheet.handle, placed_row, placed_col)
            }
            _ => return Ast::InvalidRef,
        };
        let Some(data) = self.sheets.get(sheet.index()) else {
            return Ast::InvalidRef;
        };
        let (row_end, col_end) = match data.spill.installed((row, column)) {
            Some(range) => (range.row_end, range.col_end),
            None if self.holds_formula(sheet, row, column) => (row, column),
            None => return Ast::InvalidRef,
        };
        let sheet_ref = SheetRef { handle: sheet };
        Ast::AbsRange(
            sheet_ref,
            row,
            column,
            row_end,
            col_end,
            RangeFlags::ABSOLUTE,
        )
    }

    /// [`Self::spill_reference`] for a formula that uses it: its size alone is a read
    /// of the anchor.
    pub(in crate::eval) fn read_spill_reference(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Ast {
        let reference = self.spill_reference(arguments, at.sheet);
        if let Ast::AbsRange(anchor, row, column, ..) = reference {
            let at_anchor = EvalAt::new(anchor.handle, at.depth + 1);
            self.eval_at(at_anchor, usize_from_u32(row), usize_from_u32(column), pass);
        }
        reference
    }

    /// Whether the cell at `row`, `column` of `sheet` holds a formula.
    fn holds_formula(&self, sheet: SheetHandle, row: u32, column: u32) -> bool {
        cell_key(usize_from_u32(row), usize_from_u32(column))
            .and_then(|key| self.sheets[sheet].formulas.get(key, &self.formula_slots))
            .is_some()
    }
}
