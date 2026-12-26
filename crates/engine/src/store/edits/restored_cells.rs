//! What turns the cells of a sheet into those of an older version of the workbook. Its rows
//! and columns come first: written back in other rows, every cell below an inserted one
//! would change, and nobody else could undo what they did there.

use rustc_hash::FxHashMap;
use sheetwrite_base::{Area, Axis, CellPos, Shift};
use sheetwrite_document::{
    BlockParts, CellBlock, CellChange, CellOffset, Change, ChangeRefusal, KeptLines, MoveChange,
    SheetArea, SheetId, StyleId, StyleRuns,
};
use sheetwrite_history::{CompareFault, Difference, LogStart, Part, SheetLog, SheetSize, Window};

use super::held_cells::cells_of;
use crate::cell_area::area_between;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// The cells that are read and compared together.
const PIECE_CELL_COUNT: u32 = 65_536;

/// What a style of each workbook is called here, by its number there.
struct StyleNumbers {
    now: Vec<u32>,
    version: Vec<u32>,
}

impl CellStore {
    /// The changes after which the rows, or columns, that `kept` names are in the places
    /// that they have in `version`. Without it, all of them stay.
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
        let count_in = |workbook: &Self| -> Result<u32, ChangeRefusal> {
            let (row_count, column_count) = workbook.stored_size(sheet_id)?;
            Ok(u32_from_usize(match axis {
                Axis::Row => row_count,
                Axis::Column => column_count,
            }))
        };

        let edits = KeptLines::way_back(kept, axis, count_in(self)?, count_in(version)?)
            .ok_or(ChangeRefusal::Fault("the way back of kept lines"))?;
        let changes = edits.into_iter().map(|edit| {
            Change::from(MoveChange::Shift {
                sheet: sheet_id.clone(),
                shift: Shift::Lines(edit),
            })
        });
        Ok(changes.collect())
    }

    /// The changes after which the cells of the sheet are those of `version`. Both have
    /// the sheet, and the same tab names, which formulas are written with.
    ///
    /// # Errors
    ///
    /// When cells of one of the two aren't loaded, or can't be read.
    pub(crate) fn cells_as_in(
        &mut self,
        version: &Self,
        sheet_id: &SheetId,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        let styles = self.style_numbers(version);
        let mut changes = Vec::new();
        for area in self.pieces_of(version, sheet_id)? {
            let cells = SheetArea {
                sheet_id: sheet_id.clone(),
                area,
            };
            changes.extend(self.piece_as_in(version, &cells, &styles)?);
        }

        Ok(changes)
    }

    fn handle_of(&self, sheet_id: &SheetId) -> Result<SheetHandle, ChangeRefusal> {
        self.tabs
            .with_id(sheet_id)
            .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))
    }

    /// Rows and columns. Every cell behind them is blank.
    fn stored_size(&self, sheet_id: &SheetId) -> Result<(usize, usize), ChangeRefusal> {
        let cells = &self.sheets[self.handle_of(sheet_id)?].cells;
        Ok((cells.row_count(), cells.n_cols()))
    }

    /// Adds the styles that only `version` has.
    fn style_numbers(&mut self, version: &Self) -> StyleNumbers {
        let not_listed = [0, StyleId::PLAIN.number()];
        let listed = version.styles.formats();
        let own = listed.map(|style| self.styles.add(style.clone()).number());
        let of_version = not_listed.into_iter().chain(own).collect();

        let count = not_listed.len() + self.styles.formats().count();
        StyleNumbers {
            now: (0..u32_from_usize(count)).collect(),
            version: of_version,
        }
    }

    /// All cells that one of the two stores, without those between a long column and a wide row.
    fn pieces_of(&self, version: &Self, sheet_id: &SheetId) -> Result<Vec<Area>, ChangeRefusal> {
        let (own, there) = (self.stored_size(sheet_id)?, version.stored_size(sheet_id)?);
        let (short, long) = if own.0 <= there.0 {
            (own, there)
        } else {
            (there, own)
        };

        let mut pieces = Vec::new();
        for (rows, column_count) in [(0..short.0, short.1.max(long.1)), (short.0..long.0, long.1)] {
            let Some(last_column) = column_count.checked_sub(1).map(u32_from_usize) else {
                continue;
            };
            let height = usize_from_u32(PIECE_CELL_COUNT)
                .div_euclid(column_count)
                .max(1);
            let end = rows.end;
            let of_rows = rows.step_by(height).filter_map(|start| {
                let last_row = u32_from_usize(end.min(start + height) - 1);
                area_between((u32_from_usize(start), 0), (last_row, last_column))
            });
            pieces.extend(of_rows);
        }
        Ok(pieces)
    }

    fn block_to_compare(&self, cells: &SheetArea) -> Result<CellBlock, ChangeRefusal> {
        let (row_count, column_count) = self.stored_size(&cells.sheet_id)?;
        let last = (row_count.checked_sub(1), column_count.checked_sub(1));
        let stored = if let (Some(row), Some(column)) = last {
            area_between((0, 0), (u32_from_usize(row), u32_from_usize(column)))
        } else {
            None
        };

        if let Some(area) = stored.and_then(|own| own.intersection(cells.area)) {
            let held = SheetArea {
                sheet_id: cells.sheet_id.clone(),
                area,
            };
            if let Some(at) = self.first_cell_not_loaded(&held) {
                return Err(ChangeRefusal::NotLoaded(SheetArea {
                    area: Area::new(at, at),
                    ..held
                }));
            }
        }

        let sheet = self.handle_of(&cells.sheet_id)?;
        Ok(self.block_before(sheet, cells.area, BlockParts::ContentAndStyles)?)
    }

    fn piece_as_in(
        &self,
        version: &Self,
        cells: &SheetArea,
        styles: &StyleNumbers,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        let now = self.block_to_compare(cells)?;
        let then = version.block_to_compare(cells)?;
        let (first, last) = (cells.area.first(), cells.area.last());
        let size = SheetSize::new(last.row.index() + 1, last.col.index() + 1)
            .ok_or(ChangeRefusal::Fault("the size of a compared sheet"))?;
        let in_both = SheetLog::new(LogStart::Earlier(size))
            .finish(size)
            .map_err(|_| ChangeRefusal::Fault("a sheet that two versions have"))?;
        let compare = || -> Result<_, CompareFault> {
            let later = Window::new(first, &now, &styles.now)?;
            let earlier = Window::new(first, &then, &styles.version)?;
            let whole = Part {
                from: 0,
                count_max: usize::MAX,
            };
            in_both.compare(cells.area, &later, Some(&earlier), whole)
        };
        let differing = compare()
            .map_err(|_| ChangeRefusal::Fault("the comparison of two versions"))?
            .list;

        let mut changes = Vec::new();
        let has_other_content = |difference: Difference| {
            difference.value || difference.formula || difference.presence.is_some()
        };
        let places: Vec<CellPos> = differing
            .iter()
            .filter(|change| has_other_content(change.difference))
            .map(|change| change.cell)
            .collect();
        if !places.is_empty() {
            let there = version.handle_of(&cells.sheet_id)?;
            changes.push(Change::from(CellChange::ScatteredCells {
                sheet: cells.sheet_id.clone(),
                cells: version.scattered_before(there, places, BlockParts::Content)?,
            }));
        }

        let restyled = differing.iter().filter(|change| change.difference.style);
        let new_styles = restyled
            .map(|change| {
                let (row, column) = (change.cell.row.index(), change.cell.col.index());
                let offset = CellOffset {
                    row: row - first.row.index(),
                    column: column - first.col.index(),
                };
                then.styles()
                    .and_then(|of_block| of_block.style(offset))
                    .and_then(|number| styles.version.get(usize_from_u32(number)))
                    .map(|&own| ((row, column), own))
                    .ok_or(ChangeRefusal::Fault("the style of an older version"))
            })
            .collect::<Result<FxHashMap<_, _>, _>>()?;
        if !new_styles.is_empty() {
            // The other cells stay out: a lock on one of them can't stop the step then, and
            // others can still undo what they did there.
            let of_each_cell = cells_of(cells.area).map(|at| new_styles.get(&at).copied());
            changes.push(Change::from(CellChange::Styles {
                sheet: cells.sheet_id.clone(),
                styles: StyleRuns::new(cells.area, of_each_cell)
                    .ok_or(ChangeRefusal::Fault("the styles of an older version"))?,
            }));
        }

        Ok(changes)
    }
}

#[cfg(test)]
mod tests;
