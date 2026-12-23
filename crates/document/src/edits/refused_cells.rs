//! What protected ranges say about one change to cells.

use sheetwrite_base::Area;

use crate::edits::apply::Permissions;
use crate::edits::problems::RefusedCells;
use crate::edits::target::Target;
use crate::edits::whole_rows::{check_cut, check_line_move, check_removal, check_sort};
use crate::edits::workbook::{EditedSheet, ProtectedWorkbook};

/// Cells that a change touches.
#[derive(Clone, Copy, Debug)]
pub struct TouchedCells<'s> {
    pub sheet: &'s EditedSheet,
    pub area: Area,
    pub touch: Touch<'s>,
}

/// What a change does to cells.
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

/// The cells that the caller may not change, as the workbook is now. Only a write
/// can go on without them.
#[must_use]
pub fn refused_cells(
    touched: &TouchedCells<'_>,
    workbook: &dyn ProtectedWorkbook,
    given: &Permissions,
) -> Vec<RefusedCells> {
    let cells = Target {
        sheet: touched.sheet,
        area: touched.area,
    };

    match touched.touch {
        Touch::Write | Touch::Remove => check_removal(&cells, workbook, given),
        Touch::MoveLines => check_line_move(&cells, workbook, given),
        Touch::Sort => check_sort(&cells, workbook, given),
        Touch::Cut {
            target_sheet,
            target,
        } => {
            let onto = Target {
                sheet: target_sheet,
                area: target,
            };
            check_cut(&cells, &onto, workbook, given)
        }
    }
}
