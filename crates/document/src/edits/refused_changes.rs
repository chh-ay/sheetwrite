//! What protected ranges say about the operations of an app that makes them itself.
//! It leaves the refused cells out, or doesn't make the operation.

use sheetwrite_base::Area;

use crate::edits::apply::Permissions;
use crate::edits::closed_cells::{closed_cells, closed_ranges};
use crate::edits::problems::{refused_cells, RefusedCells};
use crate::edits::target::Target;
use crate::edits::whole_rows::{check_cut, check_line_move, check_removal, check_sort};
use crate::edits::workbook::{EditedSheet, ProtectedWorkbook};

/// Cells that an operation touches.
#[derive(Clone, Copy, Debug)]
pub struct TouchedCells<'s> {
    /// The place of the operation in its list. One can touch several areas.
    pub operation: u32,
    pub sheet: &'s EditedSheet,
    pub area: Area,
    pub touch: Touch<'s>,
}

/// What an operation does to cells.
#[derive(Clone, Copy, Debug)]
pub enum Touch<'s> {
    /// Gives them other contents or styles, or none. Each cell can be left out.
    Write,
    /// Takes them away, or puts them under a merge.
    Remove,
    /// Gives whole rows or columns another place.
    MoveLines,
    Sort,
    Cut {
        target_sheet: &'s EditedSheet,
        target: Area,
    },
}

/// Areas that operations write, each with the number of its operation.
type WrittenAreas = Vec<(u32, Area)>;

/// The cells of the operations that the caller may not change, as the workbook is
/// now, in the order of the operations. The number is that of the operation.
///
/// Only writes can go on without these cells.
#[must_use]
pub fn refused_changes(
    touched: &[TouchedCells<'_>],
    workbook: &dyn ProtectedWorkbook,
    given: &Permissions,
) -> Vec<(u32, RefusedCells)> {
    let mut refused = Vec::new();
    let mut writes: Vec<(&EditedSheet, WrittenAreas)> = Vec::new();

    for &cells in touched {
        let target = Target {
            sheet: cells.sheet,
            area: cells.area,
        };
        let of_operation = match cells.touch {
            Touch::Write => {
                let same_sheet = writes
                    .iter_mut()
                    .find(|(sheet, _)| sheet.sheet_id == cells.sheet.sheet_id);
                let written = (cells.operation, cells.area);
                match same_sheet {
                    Some((_, others)) => others.push(written),
                    None => writes.push((cells.sheet, vec![written])),
                }
                continue;
            }
            Touch::Remove => check_removal(&target, workbook, given),
            Touch::MoveLines => check_line_move(&target, workbook, given),
            Touch::Sort => check_sort(&target, workbook, given),
            Touch::Cut {
                target_sheet,
                target: pasted,
            } => {
                let onto = Target {
                    sheet: target_sheet,
                    area: pasted,
                };
                check_cut(&target, &onto, workbook, given)
            }
        };
        refused.extend(of_operation.into_iter().map(|one| (cells.operation, one)));
    }

    for (sheet, written) in writes {
        refused.extend(refused_writes(sheet, &written, workbook, given));
    }

    refused.sort_by_key(|&(operation, _)| operation);
    refused
}

/// All writes to a sheet are asked about together, because a lock costs little for
/// one more cell and much for one more question.
fn refused_writes(
    sheet: &EditedSheet,
    written: &[(u32, Area)],
    workbook: &dyn ProtectedWorkbook,
    given: &Permissions,
) -> Vec<(u32, RefusedCells)> {
    let formulas = workbook.formula_references();
    let mut refused = Vec::new();

    for range in closed_ranges(workbook, given, &sheet.sheet_id) {
        let closed = closed_cells(workbook, &sheet.sheet_id, range, written);
        for places in closed.chunk_by(|one, next| one.operation == next.operation) {
            for one in refused_cells(range, sheet, places, formulas) {
                refused.extend(places.first().map(|place| (place.operation, one)));
            }
        }
    }

    refused
}
