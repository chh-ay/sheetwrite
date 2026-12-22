use sheetwrite_base::{Area, Axis, CellPos, Col, Row};

use super::any_node;
use crate::calc::{Ast, RangeFlags};
use crate::sheet_handle::SheetHandle;

/// A cell or a range that a formula names.
#[derive(Clone, Copy, Debug)]
pub(super) struct Reference {
    pub(super) sheet: SheetHandle,
    pub(super) area: Area,
    /// `None` for a table's cells, which have no `$` to write.
    flags: Option<RangeFlags>,
}

impl Reference {
    fn new(
        sheet: SheetHandle,
        first: (u32, u32),
        last: (u32, u32),
        flags: Option<RangeFlags>,
    ) -> Option<Self> {
        let place = |(row, column): (u32, u32)| {
            Some(CellPos {
                row: Row::new(row)?,
                col: Col::new(column)?,
            })
        };

        Some(Self {
            sheet,
            area: Area::new(place(first)?, place(last)?),
            flags,
        })
    }

    /// The direction a range of one row or one column runs in, when a copy of
    /// the formula would move at least one of its ends that way.
    pub(super) fn movable_line(&self) -> Option<Axis> {
        let flags = self.flags?;
        let (is_one_row, is_one_column) = (
            self.area.first().row == self.area.last().row,
            self.area.first().col == self.area.last().col,
        );

        match (is_one_row, is_one_column) {
            (false, true) => (!flags.start.row_abs() || !flags.end.row_abs()).then_some(Axis::Row),
            (true, false) => {
                (!flags.start.col_abs() || !flags.end.col_abs()).then_some(Axis::Column)
            }
            (true, true) | (false, false) => None,
        }
    }
}

/// The references a formula writes out; what a name or `OFFSET` points to isn't
/// among them.
pub(super) fn written_references(formula: &Ast, sheet: SheetHandle) -> Vec<Reference> {
    let mut references = Vec::new();
    any_node(formula, &mut |node| {
        references.extend(written_reference(node, sheet));
        false
    });

    references
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "picks the reference kinds of many; the others name no cells of this workbook"
)]
pub(super) fn written_reference(node: &Ast, own_sheet: SheetHandle) -> Option<Reference> {
    match *node {
        Ast::Cell(row, column, flags) => {
            let both = RangeFlags {
                start: flags,
                end: flags,
            };
            Reference::new(own_sheet, (row, column), (row, column), Some(both))
        }
        Ast::AbsCell(sheet, row, column, flags) => {
            let both = RangeFlags {
                start: flags,
                end: flags,
            };
            Reference::new(sheet.handle, (row, column), (row, column), Some(both))
        }
        Ast::Range(top, left, bottom, right, flags) => {
            Reference::new(own_sheet, (top, left), (bottom, right), Some(flags))
        }
        Ast::AbsRange(sheet, top, left, bottom, right, flags) => {
            Reference::new(sheet.handle, (top, left), (bottom, right), Some(flags))
        }
        Ast::Structured(table) => {
            let cells = table.cells().ok()?;
            Reference::new(
                cells.sheet,
                (cells.row_start, cells.col_start),
                (cells.row_end, cells.col_end),
                None,
            )
        }
        _ => None,
    }
}
