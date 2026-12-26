//! How large the engine makes each sheet at first: as large as its cells before and after the
//! edits need. Formulas read cells past the end as blank.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::CellPos;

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

/// Also as large as the blank cells with a format of their own need.
pub(crate) fn sizes_with_formats(workbook: &WorkbookFile) -> Vec<SheetSize> {
    let mut sizes = sizes_of_sheets(workbook);
    for (size, sheet) in sizes.iter_mut().zip(&workbook.sheets) {
        for (at, _, _) in sheet.formatted_cells() {
            size.grow_to(at);
        }
    }
    sizes
}
