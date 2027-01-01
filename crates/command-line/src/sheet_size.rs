//! How large the engine makes each sheet at first: as large as its cells before and after the
//! edits need. Formulas read cells past the end as blank.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos, Lines};
use sheetwrite_document::{without_unused_lines, AreaIndex};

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

    fn cut(self, whole_lines: Area) -> Area {
        let rows = Lines::new(Axis::Row, 0, self.row_count);
        let columns = Lines::new(Axis::Column, 0, self.column_count);
        let stored = rows.zip(columns).map(|(high, wide)| {
            let first = whole_lines.with_lines(high);
            first.with_lines(wide)
        });
        stored.map_or(whole_lines, |cells| {
            without_unused_lines(whole_lines, cells)
        })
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

/// Where the formats of a sheet have to be there before the edits.
#[derive(Debug)]
pub(crate) struct SheetRoom {
    pub(crate) size: SheetSize,
    /// The cells into which text is typed. Whole rows and columns end with the sheet.
    pub(crate) typed: Vec<Area>,
}

/// As large as the cells need, and the blank ones whose format counts for an edit: all of a
/// protected sheet that is written, because it can lock them, and those into which text is typed.
/// `reached` has one entry for each sheet.
pub(crate) fn rooms_for_formats(
    workbook: &WorkbookFile,
    reached: &[ReachedCells],
) -> Vec<SheetRoom> {
    let sheets = workbook.sheets.iter().zip(reached);
    let sizes = sizes_of_sheets(workbook).into_iter();
    sizes
        .zip(sheets)
        .map(|(mut size, (sheet, cells))| {
            let (whole_lines, mut typed): (Vec<Area>, Vec<Area>) =
                cells.typed.iter().partition(|area| has_whole_lines(**area));
            let can_lock = sheet.protection.is_some() && cells.is_written;
            let areas: AreaIndex = typed.iter().copied().collect();
            let is_typed = |at| areas.meeting(Area::new(at, at)).next().is_some();
            for (at, _, _) in sheet.formatted_cells() {
                if !size.holds(at) && (can_lock || is_typed(at)) {
                    size.grow_to(at);
                }
            }
            for (area, _) in sheet.row_formats_in(&typed) {
                size.grow_to(area.last());
            }
            // Whole rows have their own last row, and only their columns end with the sheet.
            for area in &whole_lines {
                let used = [size.cut(*area)];
                for (formatted, _) in sheet.row_formats_in(&used) {
                    size.grow_to(formatted.last());
                }
            }

            typed.extend(whole_lines.into_iter().map(|area| size.cut(area)));
            SheetRoom { size, typed }
        })
        .collect()
}

pub(crate) fn has_whole_lines(area: Area) -> bool {
    let mut axes = [Axis::Row, Axis::Column].into_iter();
    axes.any(|axis| area.lines(axis).is_whole_sheet())
}
