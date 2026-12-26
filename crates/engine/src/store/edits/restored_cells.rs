//! What turns the cells of a sheet into those of an older version of the workbook. Its rows
//! and columns come first: written back in other rows, every cell below an inserted one
//! would change, and nobody else could undo what they did there.

use sheetwrite_base::{Area, Axis, CellPos, Shift};
use sheetwrite_document::{
    BlockParts, CellOffset, Change, ChangeRefusal, KeptLines, SheetArea, SheetId, StyleId,
    StyleRuns,
};
use sheetwrite_history::{Piece, Sheet, Window};

use super::held_cells::cells_of;
use super::made_changes::no_memory;
use crate::cell_area::area_between;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::store::CellStore;

/// The cells that are read and compared together.
const PIECE_CELL_COUNT: u32 = 65_536;

impl CellStore {
    /// The changes after which the sheet has as many rows, or columns, as in `version`.
    /// Those that `kept` names are in their old places then. Without it, the lines come and
    /// go at the end.
    ///
    /// # Errors
    ///
    /// When one of the two doesn't have the sheet.
    pub(crate) fn lines_as_in(
        &self,
        version: &Self,
        sheet_id: &SheetId,
        axis: Axis,
        kept: &[KeptLines],
    ) -> Result<Vec<Change>, ChangeRefusal> {
        let count_in = |workbook: &Self| {
            let sheet = workbook.tabs.with_id(sheet_id);
            let sheet = sheet.ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))?;
            let cells = &workbook.sheets[sheet].cells;
            Ok(u32_from_usize(match axis {
                Axis::Row => cells.row_count(),
                Axis::Column => cells.n_cols(),
            }))
        };

        let edits = KeptLines::way_back(kept, axis, count_in(self)?, count_in(version)?);
        let edits = edits.ok_or(ChangeRefusal::NotMadeHere)?.into_iter();
        let changes = edits.map(|edit| Change::Shift {
            sheet: sheet_id.clone(),
            shift: Shift::Lines(edit),
        });
        Ok(changes.collect())
    }

    /// The changes after which the cells of the sheet are those of `version`. Both have
    /// the sheet with the same size and the same tab names, which formulas are written with.
    ///
    /// # Errors
    ///
    /// When cells of one of the two aren't loaded, or can't be read.
    pub(crate) fn cells_as_in(
        &mut self,
        version: &Self,
        sheet_id: &SheetId,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        let own_styles = self.own_styles_of(version);
        let mut changes = Vec::new();
        for area in self.pieces_of(sheet_id)? {
            let cells = SheetArea {
                sheet_id: sheet_id.clone(),
                area,
            };
            changes.extend(self.piece_as_in(version, &cells, &own_styles)?);
        }

        Ok(changes)
    }

    /// For each style of `version`, by its number there, the number of the same style here.
    fn own_styles_of(&mut self, version: &Self) -> Vec<u32> {
        let listed = version.styles.formats();
        let own = listed.map(|style| self.styles.add(style.clone()).number());
        let not_listed = [0, StyleId::PLAIN.number()].into_iter();
        not_listed.chain(own).collect()
    }

    /// Whole rows, from the first to the last.
    fn pieces_of(&self, sheet_id: &SheetId) -> Result<Vec<Area>, ChangeRefusal> {
        let sheet = self.tabs.with_id(sheet_id);
        let sheet = sheet.ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))?;
        let cells = &self.sheets[sheet].cells;
        let (row_count, column_count) = (cells.row_count(), cells.n_cols());
        let Some(last_column) = column_count.checked_sub(1).map(u32_from_usize) else {
            return Ok(Vec::new());
        };

        let height = usize_from_u32(PIECE_CELL_COUNT)
            .div_euclid(column_count)
            .max(1);
        let starts = (0..row_count).step_by(height);
        let pieces = starts.filter_map(|start| {
            let last_row = u32_from_usize(row_count.min(start + height) - 1);
            area_between((u32_from_usize(start), 0), (last_row, last_column))
        });
        Ok(pieces.collect())
    }

    fn piece_as_in(
        &self,
        version: &Self,
        cells: &SheetArea,
        own_styles: &[u32],
    ) -> Result<Vec<Change>, ChangeRefusal> {
        for workbook in [self, version] {
            if let Some(at) = workbook.first_cell_not_loaded(cells) {
                let mut missing = cells.clone();
                missing.area = Area::new(at, at);
                return Err(ChangeRefusal::NotLoaded(missing));
            }
        }

        let read = |workbook: &Self| {
            let sheet = workbook.tabs.with_id(&cells.sheet_id);
            let sheet = sheet.ok_or_else(|| ChangeRefusal::NoSuchSheet(cells.sheet_id.clone()))?;
            let block = workbook.block_before(sheet, cells.area, BlockParts::ContentAndStyles);
            block.map(|block| (sheet, block)).map_err(no_memory)
        };
        let ((_, now), (there, then)) = (read(self)?, read(version)?);
        let windows = (Window::new(&now, &[]), Window::new(&then, own_styles));
        let (Some(window), Some(earlier)) = windows else {
            return Err(ChangeRefusal::NotMadeHere);
        };

        let first = CellOffset { row: 0, column: 0 };
        let piece = Piece {
            area: cells.area,
            window,
            first,
        };
        let last = cells.area.last();
        let sheet = Sheet::of_both(last.row.index() + 1, last.col.index() + 1);
        let found = sheet.compare(&piece, Some(&earlier), 0, usize::MAX);
        let found = found.ok_or(ChangeRefusal::NotMadeHere)?.list;

        let mut changes = Vec::new();
        let has_other_content = |difference: sheetwrite_history::Difference| {
            difference.value || difference.formula || difference.presence.is_some()
        };
        let places: Vec<CellPos> = found
            .iter()
            .filter(|change| has_other_content(change.difference))
            .map(|change| change.cell)
            .collect();
        if !places.is_empty() {
            let content = version.scattered_before(there, places, BlockParts::Content);
            changes.push(Change::ScatteredCells {
                sheet: cells.sheet_id.clone(),
                cells: content.map_err(no_memory)?,
            });
        }

        let restyled = found.iter().filter(|change| change.difference.style);
        let corners = restyled.fold(None, |around: Option<[u32; 4]>, change| {
            let (row, column) = (change.cell.row.index(), change.cell.col.index());
            let [top, left, bottom, right] = around.unwrap_or([row, column, row, column]);
            Some([
                top.min(row),
                left.min(column),
                bottom.max(row),
                right.max(column),
            ])
        });
        let around = corners
            .and_then(|[top, left, bottom, right]| area_between((top, left), (bottom, right)));
        if let Some(area) = around {
            let data = &version.sheets[there].cells;
            let styles = cells_of(area).map(|(row, column)| {
                let index = data.index(usize_from_u32(row), usize_from_u32(column));
                own_styles
                    .get(usize_from_u32(data.style_at(index)))
                    .copied()
            });
            let styles = StyleRuns::new(area, styles).ok_or(ChangeRefusal::NotMadeHere)?;
            changes.push(Change::Styles {
                sheet: cells.sheet_id.clone(),
                styles,
            });
        }

        Ok(changes)
    }
}

#[cfg(test)]
mod tests;
