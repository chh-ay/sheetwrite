//! How large the engine makes each sheet at first: as large as its cells before and after the
//! edits need. Formulas read cells past the end as blank.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos};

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
        let areas = AreasByRow::new(on_sheet.map(|(_, area)| *area));
        for (at, _, _) in sheet.formatted_cells() {
            if !size.holds(at) && (sheet.protection.is_some() || areas.contain(at)) {
                size.grow_to(at);
            }
        }
    }
    sizes
}

/// A file can have a million cells with a format, and a list thousands of edits. So a cell asks
/// only the areas that reach its row.
struct AreasByRow {
    /// By their first row. The middle one is the top of a search tree, with the halves beside it
    /// below it. Each has the last row that its part of the tree reaches.
    areas: Vec<(Area, u32)>,
}

impl AreasByRow {
    fn new(typed: impl Iterator<Item = Area>) -> Self {
        let mut areas: Vec<(Area, u32)> = typed.map(|area| (area, 0)).collect();
        areas.sort_unstable_by_key(|(area, _)| area.first().row.index());
        set_reach(&mut areas);
        Self { areas }
    }

    fn contain(&self, at: CellPos) -> bool {
        one_contains(&self.areas, at)
    }
}

fn set_reach(areas: &mut [(Area, u32)]) -> u32 {
    let (before, rest) = areas.split_at_mut(areas.len() / 2);
    let Some(((area, reach), after)) = rest.split_first_mut() else {
        return 0;
    };
    let below = set_reach(before).max(set_reach(after));
    *reach = area.last().row.index().max(below);
    *reach
}

fn one_contains(areas: &[(Area, u32)], at: CellPos) -> bool {
    let (before, rest) = areas.split_at(areas.len() / 2);
    let Some(((area, reach), after)) = rest.split_first() else {
        return false;
    };
    at.row.index() <= *reach
        && (area.contains(at)
            || one_contains(before, at)
            || (area.first().row <= at.row && one_contains(after, at)))
}

#[cfg(test)]
mod tests;
