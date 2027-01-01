//! How large the engine makes each sheet at first: as large as its cells before and after the
//! edits need. Formulas read cells past the end as blank.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::AreaIndex;

use crate::workbook_file::WorkbookFile;

#[derive(Clone, Copy, Debug)]
pub(crate) struct SheetSize {
    pub(crate) row_count: u32,
    pub(crate) column_count: u32,
}

impl SheetSize {
    /// Rows, then columns.
    pub(crate) const fn as_counts(self) -> (usize, usize) {
        (
            usize_from_u32(self.row_count),
            usize_from_u32(self.column_count),
        )
    }

    pub(crate) const fn holds(self, at: CellPos) -> bool {
        at.row.index() < self.row_count && at.col.index() < self.column_count
    }

    fn grow_to(&mut self, last: CellPos) {
        self.row_count = self.row_count.max(last.row.index() + 1);
        self.column_count = self.column_count.max(last.col.index() + 1);
    }
}

/// What the edits reach on a sheet.
#[derive(Clone, Debug, Default)]
pub(crate) struct ReachedCells {
    pub(crate) is_written: bool,
    /// Text is typed there, and what it means depends on the format of the cell.
    pub(crate) typed: Vec<Area>,
}

pub(crate) fn sizes_of_sheets(workbook: &WorkbookFile) -> Vec<SheetSize> {
    workbook
        .sheets
        .iter()
        .map(|sheet| {
            let mut size = SheetSize {
                row_count: 1,
                column_count: 1,
            };
            for area in [sheet.used_area_in_file, sheet.used_area].iter().flatten() {
                size.grow_to(area.last());
            }
            size
        })
        .collect()
}

/// Also as large as the blank cells need whose format counts for an edit: all of a protected sheet
/// that is written, because it can lock them, and those into which text is typed. `reached` has one
/// entry for each sheet.
pub(crate) fn sizes_with_formats(
    workbook: &WorkbookFile,
    reached: &[ReachedCells],
) -> Vec<SheetSize> {
    let mut sizes = sizes_of_sheets(workbook);
    let sheets = workbook.sheets.iter().zip(reached);
    for (size, (sheet, cells)) in sizes.iter_mut().zip(sheets) {
        let can_lock = sheet.protection.is_some() && cells.is_written;
        let areas: AreaIndex = cells.typed.iter().copied().collect();
        let is_typed = |at| areas.meeting(Area::new(at, at)).next().is_some();
        for (at, _, _) in sheet.formatted_cells() {
            if !size.holds(at) && (can_lock || is_typed(at)) {
                size.grow_to(at);
            }
        }
        for (area, _) in sheet.row_formats_in(&cells.typed) {
            size.grow_to(area.last());
        }
    }
    sizes
}
