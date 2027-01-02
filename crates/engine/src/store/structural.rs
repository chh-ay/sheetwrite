//! Row and column inserts, removals and moves, and the reference rewrites
//! they cause in formulas, defined names and tables.

use super::lost_formulas::{CellBefore, KeptCells, LostFormulas, LostSources};
use super::objects::{NotMoved, ObjectMove};
use super::*;
use crate::calc::{inserted_or_removed, is_external_sheet, AxisEdit};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::place::FormulaOriginGuard;
use crate::tables::TableEdit;
use sheetwrite_base::{Axis, LineMove, LineShift, Lines, Shift};
use sheetwrite_document::{MadeBy, NoRoom};

/// Rows and columns.
type Size = (usize, usize);

impl CellStore {
    pub fn add_rows(&mut self, sheet: u32, at: usize, count: usize) -> Option<LostFormulas> {
        self.insert_lines(SheetHandle::from_raw(sheet), Axis::Row, at, count)
            .map(LostFormulas::new)
    }

    pub fn remove_rows(&mut self, sheet: u32, at: usize, count: usize) -> Option<LostFormulas> {
        self.remove_rows_made_by(sheet, at, count, MadeBy::ThisPerson)
    }

    pub fn remove_rows_made_by(
        &mut self,
        sheet: u32,
        at: usize,
        count: usize,
        made_by: MadeBy,
    ) -> Option<LostFormulas> {
        self.remove_existing(
            SheetHandle::from_raw(sheet),
            (Axis::Row, at, count),
            made_by,
        )
        .map(LostFormulas::new)
    }

    pub fn insert_cols(&mut self, sheet: u32, at: usize, count: usize) -> Option<LostFormulas> {
        self.insert_lines(SheetHandle::from_raw(sheet), Axis::Column, at, count)
            .map(LostFormulas::new)
    }

    pub fn remove_cols(&mut self, sheet: u32, at: usize, count: usize) -> Option<LostFormulas> {
        self.remove_lines(SheetHandle::from_raw(sheet), Axis::Column, at, count)
            .map(LostFormulas::new)
    }

    pub fn resize_rows(&mut self, sheet: u32, length: usize) -> bool {
        self.resize_sheet(SheetHandle::from_raw(sheet), Axis::Row, length)
    }

    pub fn resize_columns(&mut self, sheet: u32, length: usize) -> bool {
        self.resize_sheet(SheetHandle::from_raw(sheet), Axis::Column, length)
    }
}

impl CellStore {
    /// Inserts `count` blank rows or columns at `at`, or at the sheet's end when
    /// `at` is past it. Returns the formulas that removing them again would not
    /// restore; `None`, changing nothing, when the sheet is missing or cannot
    /// hold them.
    pub(crate) fn insert_lines(
        &mut self,
        sheet: SheetHandle,
        axis: Axis,
        at: usize,
        count: usize,
    ) -> Option<Vec<CellBefore>> {
        let length = self.sheet_length(sheet, axis)?;
        if count == 0 {
            return Some(Vec::new());
        }

        let first = u32::try_from(at.min(length)).ok()?;
        let lines = Lines::new(axis, first, u32::try_from(count).ok()?)?;

        self.shift_lines(
            sheet,
            lines,
            true,
            MadeBy::ThisPerson,
            &KeptCells::default(),
        )
        .ok()
    }

    /// Removes `count` rows or columns from `at`, as many as the sheet has.
    /// Returns the formulas outside them that inserting them again would not
    /// restore; `None`, changing nothing, when the sheet is missing or the edit
    /// is refused.
    pub(crate) fn remove_lines(
        &mut self,
        sheet: SheetHandle,
        axis: Axis,
        at: usize,
        count: usize,
    ) -> Option<Vec<CellBefore>> {
        self.remove_existing(sheet, (axis, at, count), MadeBy::ThisPerson)
    }

    fn remove_existing(
        &mut self,
        sheet: SheetHandle,
        (axis, at, count): (Axis, usize, usize),
        made_by: MadeBy,
    ) -> Option<Vec<CellBefore>> {
        let length = self.sheet_length(sheet, axis)?;
        let removed = count.min(length.saturating_sub(at));
        if removed == 0 {
            return Some(Vec::new());
        }

        let first = u32::try_from(at).ok()?;
        let lines = Lines::new(axis, first, u32::try_from(removed).ok()?)?;

        self.shift_lines(sheet, lines, false, made_by, &KeptCells::default())
            .ok()
    }

    fn sheet_length(&self, sheet: SheetHandle, axis: Axis) -> Option<usize> {
        let cells = &self.sheets.get(sheet.index())?.cells;

        Some(match axis {
            Axis::Row => cells.row_count(),
            Axis::Column => cells.n_cols(),
        })
    }

    /// Runs an insert or removal of lines that the sheet has or that begin right behind
    /// its last one. Returns what [`Self::insert_lines`] and [`Self::remove_lines`] do,
    /// without the cells of `kept`.
    pub(crate) fn shift_lines(
        &mut self,
        sheet: SheetHandle,
        lines: Lines,
        inserted: bool,
        made_by: MadeBy,
        kept: &KeptCells,
    ) -> Result<Vec<CellBefore>, NotMoved> {
        let count = usize_from_u32(lines.count());
        let length = self
            .sheet_length(sheet, lines.axis())
            .ok_or(NotMoved::Invalid)?;
        let new_length = if inserted {
            length.checked_add(count)
        } else {
            length.checked_sub(count)
        }
        .ok_or(NotMoved::Invalid)?;
        let cells = &self.sheets[sheet].cells;
        let (rows, columns) = match lines.axis() {
            Axis::Row => (new_length, cells.n_cols()),
            Axis::Column => (cells.row_count(), new_length),
        };
        let shift = inserted_or_removed(lines, inserted);
        let (sheets, moved_cells) = ([sheet; 2], ObjectMove::Shift(Shift::Lines(shift)));
        let lost_cells =
            self.move_with_objects(sheets, moved_cells, made_by, |store, moved_tables| {
                let shifts = store.begin_structural_edit(sheet, rows, columns);
                shifts.then(|| store.shift_cells_and_formulas(sheet, shift, moved_tables, kept))?
            })?;
        self.shift_pivots(sheet, shift);

        let is_new = |cell: &CellBefore| !kept.contains(&cell.at);
        Ok(lost_cells.into_iter().filter(is_new).collect())
    }

    /// `None` when memory ran out: the cells and formulas stay where they were, but
    /// the spills they showed are detached.
    fn shift_cells_and_formulas(
        &mut self,
        sheet: SheetHandle,
        shift: LineShift,
        moved_tables: &mut Vec<TableEdit>,
        kept: &KeptCells,
    ) -> Option<Vec<CellBefore>> {
        let (LineShift::Insert(lines) | LineShift::Remove(lines)) = shift else {
            return None;
        };
        let edit = AxisEdit {
            shift,
            formula_sheet: sheet,
            edited_sheet: sheet,
        };
        let mut lost_cells = Vec::new();
        let names = NameScope::new(&self.bindings, sheet);
        let mut lost = LostSources::new(&mut lost_cells, names.written(self.tabs.names()), kept);
        let data = &mut self.sheets[sheet];
        let shifted = data.shift_lines(
            lines,
            matches!(shift, LineShift::Insert(_)),
            &mut self.formula_slots,
            |cell| edit.moved_cell(cell),
            // A table or a name can change its formulas later, when they have moved already.
            |entry| entry.uses_tables() || entry.uses_names() || entry.is_touched_by(&edit),
            |cell, entry| {
                // A name relative to its cell is placed from where the formula is now.
                let moved = edit.moved_cell(cell).filter(|_| entry.uses_names());
                let _origin = moved.map(FormulaOriginGuard::push);
                lost.follow(entry, &edit, names, cell);
            },
        );
        if shifted.is_err() {
            data.formulas.mark_all_dirty();
            return None;
        }

        moved_tables.extend(self.follow_lines(sheet, shift, &mut lost_cells, kept));

        Some(lost_cells)
    }

    /// Follows whole rows or columns of `sheet` that move, in every formula,
    /// defined name and table of the workbook. The cells themselves move
    /// afterwards. Returns the tables for [`Self::move_with_objects`].
    pub(crate) fn move_references(
        &mut self,
        sheet: SheetHandle,
        moved: LineMove,
    ) -> Vec<TableEdit> {
        // Undo of a move asks for its losses before the move.
        let mut lost_cells = Vec::new();
        let kept = KeptCells::default();
        let moved_tables = self.follow_lines(sheet, LineShift::Move(moved), &mut lost_cells, &kept);

        // Saved pivot output and pivot sources move as a delete where the
        // block was and an insert where it lands; core sends the moved
        // definitions again.
        self.shift_pivots(sheet, LineShift::Remove(moved.from()));
        self.shift_pivots(sheet, LineShift::Insert(moved.landing()));

        moved_tables
    }

    /// Checks that the sheet can take its new size, and moves a dense sheet
    /// to local pages when the new size passes the dense-cell limit. Then
    /// detaches spills and drops calculated values, which the edit moves.
    /// Returns `false`, changing nothing, when the new size passes Excel's
    /// sheet or the places a cell index can count, or the move to local pages fails.
    fn begin_structural_edit(&mut self, sheet: SheetHandle, rows: usize, columns: usize) -> bool {
        if sheets::check_sheet_size(rows, columns).is_err() {
            return false;
        }

        let cells = rows.saturating_mul(columns);
        let data = &self.sheets[sheet];
        // Dense sheets share the dense-cell limit across the workbook; a
        // dense sheet that would pass it continues in local pages.
        let to_local = !data.cells.is_paged() && !self.dense_cells_fit(Some(sheet), cells);
        let data = &mut self.sheets[sheet];
        if to_local && data.cells.convert_to_local_paged().is_err() {
            return false;
        }
        data.spill.clear_all(&mut data.cells);
        data.cells.invalidate_derived();
        true
    }

    /// Makes the sheet large enough for the cell in `row` and `column`, by empty lines at
    /// its end. This is no edit: every cell and reference stays, and there is nothing to
    /// undo or to send. On error nothing changes.
    pub(crate) fn grow_to_hold(
        &mut self,
        sheet: SheetHandle,
        (row, column): (usize, usize),
    ) -> Result<(), NoRoom> {
        let cells = &self.sheets[sheet].cells;
        if cells.contains_cell(row, column) {
            return Ok(());
        }

        let (rows, columns) = self.size_to_hold(sheet, (row, column))?;
        let cells_max = self.dense_cells_left(Some(sheet));
        let fits_dense = rows.saturating_mul(columns) <= cells_max;
        let cells = &mut self.sheets[sheet].cells;
        let made_pages = if cells.is_paged() || fits_dense {
            Ok(())
        } else {
            cells.convert_to_local_paged()
        };
        made_pages
            .and_then(|()| cells.grow(rows, columns, cells_max))
            .map_err(|_no_memory| NoRoom::Memory)?;

        // Formulas read cells past the end as empty, so they stay as they are. Only in a
        // linked workbook such a cell was unknown.
        if is_external_sheet(&self.tabs.names()[sheet]) {
            self.sheets[sheet].formulas.mark_dirty_rect(DirtyRect {
                row_start: 0,
                col_start: 0,
                row_end: u32_from_usize(rows - 1),
                col_end: u32_from_usize(columns - 1),
            });
        }
        Ok(())
    }

    /// The rows and columns that the sheet has once it holds this cell, too.
    pub(crate) fn size_to_hold(
        &self,
        sheet: SheetHandle,
        (row, column): (usize, usize),
    ) -> Result<Size, NoRoom> {
        let cells = &self.sheets[sheet].cells;
        let (rows, columns) = (
            cells.row_count().max(row + 1),
            cells.n_cols().max(column + 1),
        );

        sheets::check_sheet_size(rows, columns)
            .map(|()| (rows, columns))
            .map_err(|_too_large| NoRoom::FarCell)
    }

    fn resize_sheet(&mut self, sheet: SheetHandle, axis: Axis, length: usize) -> bool {
        let Some(old_length) = self.sheet_length(sheet, axis) else {
            return false;
        };
        if length == old_length {
            return true;
        }
        if length > old_length {
            let last = match axis {
                Axis::Row => (length - 1, 0),
                Axis::Column => (0, length - 1),
            };
            return self.grow_to_hold(sheet, last).is_ok();
        }

        let (Ok(first), Ok(count)) = (u32::try_from(length), u32::try_from(old_length - length))
        else {
            return false;
        };
        let Some(lines) = Lines::new(axis, first, count) else {
            return false;
        };

        let data = &self.sheets[sheet];
        let (rows, columns) = match axis {
            Axis::Row => (length, data.cells.n_cols()),
            Axis::Column => (data.cells.row_count(), length),
        };
        if data.holds_cells_in(lines) {
            return false;
        }

        let resize = |store: &mut Self| {
            let resized = store.begin_structural_edit(sheet, rows, columns)
                && store.sheets[sheet].shift_cells(lines, false).is_ok();
            for data in &mut store.sheets {
                data.formulas.mark_all_dirty();
            }
            store.graph.invalidate();

            resized
        };
        let removed = LineShift::Remove(lines);
        let moved_cells = ObjectMove::Shift(Shift::Lines(removed));
        // No object refuses to lose the last lines, whoever asks.
        let made_by = MadeBy::ThisPerson;
        let resized = self.move_with_objects([sheet; 2], moved_cells, made_by, |store, _| {
            resize(store).then(|| store.follow_moved_names())
        });
        if resized.is_ok() {
            self.shift_pivots(sheet, removed);
        }

        resized.is_ok()
    }

    /// Follows a change of the rows or columns of `edited_sheet` in every
    /// formula, defined name and table of the workbook. The formulas of the
    /// edited sheet follow an insert or removal as they move with their cells,
    /// so only those of the other sheets are left; a move finds every formula
    /// still at its cell. Adds the cells whose formula the change back would not
    /// restore to `lost_cells`.
    fn follow_lines(
        &mut self,
        edited_sheet: SheetHandle,
        shift: LineShift,
        lost_cells: &mut Vec<CellBefore>,
        kept: &KeptCells,
    ) -> Vec<TableEdit> {
        let cells_moved = !matches!(shift, LineShift::Move(_));
        let bindings = &self.bindings;
        let sheet_names = self.tabs.names();

        for (formula_sheet, sheet) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            sheet.formulas.mark_all_dirty();
            if cells_moved && formula_sheet == edited_sheet {
                continue;
            }

            let names = NameScope::new(bindings, formula_sheet);
            let mut lost = LostSources::new(lost_cells, names.written(sheet_names), kept);
            let edit = AxisEdit {
                shift,
                formula_sheet,
                edited_sheet,
            };
            let slots = &mut self.formula_slots;
            sheet.formulas.rewrite_entries(
                slots,
                |entry| entry.is_touched_by(&edit),
                |cell, entry| lost.follow(entry, &edit, names, cell),
            );
        }

        // After the formula trees, which name the columns of the tables as they were.
        let moved_tables = self.read_shifted_tables(edited_sheet, shift, lost_cells);

        self.follow_moved_names();
        self.graph.invalidate();

        moved_tables
    }

    /// Follow a block of cells that moves, in every formula and defined
    /// name of the workbook. The cells themselves move afterwards.
    pub(crate) fn move_cell_references(&mut self, edit: &CellMove) {
        let back = edit.reversed();
        for (formula_sheet, sheet) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            let names = NameScope::new(&self.bindings, formula_sheet);
            sheet.formulas.rewrite_entries(
                &mut self.formula_slots,
                |entry| entry.is_moved_by(formula_sheet, edit, &back),
                |_, entry| {
                    entry.move_cells(names, edit);
                },
            );
            sheet.formulas.mark_all_dirty();
        }

        self.follow_moved_names();
    }
}
