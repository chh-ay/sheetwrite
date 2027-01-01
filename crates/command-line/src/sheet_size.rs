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

/// Also as large as the blank cells need whose own format counts for an edit: all of a protected
/// sheet, because it can lock them, and those into which text is `typed`, by the place of their
/// sheet.
pub(crate) fn sizes_with_formats(
    workbook: &WorkbookFile,
    typed: &[(usize, Area)],
) -> Vec<SheetSize> {
    let mut sizes = sizes_of_sheets(workbook);
    for (index, (size, sheet)) in sizes.iter_mut().zip(&workbook.sheets).enumerate() {
        let on_sheet = typed.iter().filter(|(place, _)| *place == index);
        let areas: AreaIndex = on_sheet.map(|(_, area)| *area).collect();
        let is_typed = |at| areas.meeting(Area::new(at, at)).next().is_some();
        for (at, _, _) in sheet.formatted_cells() {
            if !size.holds(at) && (sheet.protection.is_some() || is_typed(at)) {
                size.grow_to(at);
            }
        }
    }
    sizes
}
