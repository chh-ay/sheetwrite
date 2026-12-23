//! How large the engine must make each sheet. A reference past a sheet's size gives `#REF!` there,
//! although Excel reads a blank, so a sheet reaches as far as the formulas that name its cells.
//!
//! A workbook is calculated before and after its edits, and both have one size. A cell that an edit
//! clears would otherwise be missing before it too, and its readers would seem not to change.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos};

use crate::formula_tokens::FormulaTokens;
use crate::workbook_file::WorkbookFile;

/// A larger area is given to the engine as it is, which reads what the sheet has of it.
const SMALL_AREA_CELLS: u64 = 100_000;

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
    let mut sizes: Vec<SheetSize> = workbook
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
        .collect();

    let sheet_indexes = workbook.sheet_indexes();
    for (own_index, sheet) in workbook.sheets.iter().enumerate() {
        let formulas = sheet.formulas().map(|(_, formula)| formula);
        let replaced = sheet.replaced_formulas().map(|(_, formula)| formula.text());
        let references = formulas
            .chain(replaced)
            .flat_map(|formula| FormulaTokens::of(formula).references());
        for reference in references {
            let index = sheet_indexes.sheet_of(&reference, own_index);
            if let Some(size) = index.and_then(|place| sizes.get_mut(place)) {
                size.grow_to(end_to_reach(reference.area));
            }
        }
    }

    sizes
}

/// An area may reach past the sheet, as `A:A` does. Of such a large one only the first cell has to
/// be there.
fn end_to_reach(area: Area) -> CellPos {
    if is_small(area) {
        area.last()
    } else {
        area.first()
    }
}

/// Whether the sheet can be made large enough to hold all of the area.
fn is_small(area: Area) -> bool {
    let count_of = |axis| area.lines(axis).count();
    u64::from(count_of(Axis::Row)) * u64::from(count_of(Axis::Column)) <= SMALL_AREA_CELLS
}
