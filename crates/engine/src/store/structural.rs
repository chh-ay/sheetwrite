//! Row and column inserts, removals and moves, and the reference rewrites
//! they cause in formulas, defined names and tables.

use super::lost_formulas::{CellBefore, LostFormulas, LostSources};
use super::*;
use crate::calc::{carry_bounds, inserted_or_removed, AxisEdit};
use crate::eval::place::FormulaOriginGuard;
use sheetwrite_base::{Axis, LineMove, LineShift, Lines};

#[wasm_bindgen]
impl CellStore {
    /// Insert `count` rows at `at`. Returns the formulas that undo has to
    /// write again; `undefined`, changing nothing, when the sheet is missing or
    /// cannot hold the rows.
    #[wasm_bindgen(js_name = addRows)]
    pub fn add_rows(&mut self, sheet: u32, at: usize, count: usize) -> Option<LostFormulas> {
        self.insert_lines(SheetHandle::from_raw(sheet), Axis::Row, at, count)
            .map(LostFormulas::new)
    }

    /// Remove `count` rows from `at`, as many as the sheet has. Returns the
    /// formulas outside them that undo has to write again; `undefined`, changing
    /// nothing, when the sheet is missing or the edit is refused.
    #[wasm_bindgen(js_name = removeRows)]
    pub fn remove_rows(&mut self, sheet: u32, at: usize, count: usize) -> Option<LostFormulas> {
        self.remove_lines(SheetHandle::from_raw(sheet), Axis::Row, at, count)
            .map(LostFormulas::new)
    }

    /// Insert `count` columns at `at`. Returns the formulas that undo has
    /// to write again; `undefined`, changing nothing, when the sheet is missing
    /// or cannot hold the columns.
    #[wasm_bindgen(js_name = insertCols)]
    pub fn insert_cols(&mut self, sheet: u32, at: usize, count: usize) -> Option<LostFormulas> {
        self.insert_lines(SheetHandle::from_raw(sheet), Axis::Column, at, count)
            .map(LostFormulas::new)
    }

    /// Remove `count` columns from `at`, as many as the sheet has. Returns the
    /// formulas outside them that undo has to write again; `undefined`, changing
    /// nothing, when the sheet is missing or the edit is refused.
    #[wasm_bindgen(js_name = removeCols)]
    pub fn remove_cols(&mut self, sheet: u32, at: usize, count: usize) -> Option<LostFormulas> {
        self.remove_lines(SheetHandle::from_raw(sheet), Axis::Column, at, count)
            .map(LostFormulas::new)
    }

    /// Sets the number of rows of a sheet by adding or taking the last ones.
    /// Unlike `addRows` and `removeRows` there, this changes no reference.
    /// Returns `false`, changing nothing, when a row to take holds something or
    /// the sheet cannot hold the new ones.
    #[wasm_bindgen(js_name = resizeRows)]
    pub fn resize_rows(&mut self, sheet: u32, length: usize) -> bool {
        self.resize_sheet(SheetHandle::from_raw(sheet), Axis::Row, length)
    }

    /// `resizeRows` for columns.
    #[wasm_bindgen(js_name = resizeColumns)]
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
        let new_length = length.checked_add(count)?;
        if count == 0 {
            return Some(Vec::new());
        }

        let first = u32::try_from(at.min(length)).ok()?;
        let lines = Lines::new(axis, first, u32::try_from(count).ok()?)?;

        self.shift_lines(sheet, lines, new_length, true)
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
        let length = self.sheet_length(sheet, axis)?;
        let removed = count.min(length.saturating_sub(at));
        if removed == 0 {
            return Some(Vec::new());
        }

        let first = u32::try_from(at).ok()?;
        let lines = Lines::new(axis, first, u32::try_from(removed).ok()?)?;

        self.shift_lines(sheet, lines, length - removed, false)
    }

    fn sheet_length(&self, sheet: SheetHandle, axis: Axis) -> Option<usize> {
        let cells = &self.sheets.get(sheet.index())?.cells;

        Some(match axis {
            Axis::Row => cells.row_count(),
            Axis::Column => cells.n_cols(),
        })
    }

    /// Runs an insert or removal that [`Self::insert_lines`] or
    /// [`Self::remove_lines`] has checked against the sheet.
    fn shift_lines(
        &mut self,
        sheet: SheetHandle,
        lines: Lines,
        new_length: usize,
        inserted: bool,
    ) -> Option<Vec<CellBefore>> {
        let cells = &self.sheets[sheet].cells;
        let (rows, columns) = match lines.axis() {
            Axis::Row => (new_length, cells.n_cols()),
            Axis::Column => (cells.row_count(), new_length),
        };
        if !self.begin_structural_edit(sheet, rows, columns) {
            return None;
        }

        let shift = inserted_or_removed(lines, inserted);
        let edit = AxisEdit {
            shift,
            formula_sheet: sheet,
            edited_sheet: sheet,
        };
        let mut lost_cells = Vec::new();
        let names = NameScope::new(&self.bindings, sheet);
        let mut lost = LostSources::new(&mut lost_cells, names.written(&self.sheet_names));
        let data = &mut self.sheets[sheet];
        let shifted = data.shift_lines(lines, inserted, &mut self.formula_slots, |cell, entry| {
            let moved = edit.moved_cell(cell)?;

            // A name relative to its cell is placed from where the formula is now.
            let _origin = entry.uses_names().then(|| FormulaOriginGuard::push(moved));
            lost.follow(entry, &edit, names, cell);

            Some(moved)
        });
        if shifted.is_err() {
            // Memory ran out: the cells and formulas stay where they were, but
            // the spills they showed are detached.
            data.formulas.mark_all_dirty();
            return None;
        }

        self.follow_lines(sheet, shift, &mut lost_cells);
        self.shift_pivots(sheet, shift);

        Some(lost_cells)
    }

    /// Follows whole rows or columns of `sheet` that move, in every formula,
    /// defined name and table of the workbook. The cells themselves move
    /// afterwards.
    pub(crate) fn move_references(&mut self, sheet: SheetHandle, moved: LineMove) {
        // Undo of a move asks for its losses before the move.
        let mut lost_cells = Vec::new();
        self.follow_lines(sheet, LineShift::Move(moved), &mut lost_cells);

        // Saved pivot output and pivot sources move as a delete where the
        // block was and an insert where it lands; core sends the moved
        // definitions again.
        self.shift_pivots(sheet, LineShift::Remove(moved.from()));
        self.shift_pivots(sheet, LineShift::Insert(moved.landing()));
    }

    /// Checks that the sheet can take its new size, and moves a dense sheet
    /// to local pages when the new size passes the dense-cell limit. Then
    /// detaches spills and drops calculated values, which the edit moves.
    /// Returns `false`, changing nothing, when the new size passes Excel's
    /// sheet or the local-cell limit, or the move to local pages fails.
    fn begin_structural_edit(&mut self, sheet: SheetHandle, rows: usize, columns: usize) -> bool {
        if sheets::check_sheet_size(rows, columns).is_err() {
            return false;
        }

        let cells = rows.saturating_mul(columns);
        let data = &self.sheets[sheet];
        // Dense sheets share the dense-cell limit across the workbook; a
        // dense sheet that would pass it continues in local pages.
        let to_local = !data.cells.is_paged() && !self.dense_cells_fit(Some(sheet), cells);
        if (to_local || data.cells.is_local_paged())
            && !self.local_paged_cells_fit(Some(sheet), cells)
        {
            return false;
        }
        let data = &mut self.sheets[sheet];
        if to_local && data.cells.convert_to_local_paged().is_err() {
            return false;
        }
        data.spill.clear_all(&mut data.cells);
        data.cells.invalidate_derived();
        true
    }

    fn resize_sheet(&mut self, sheet: SheetHandle, axis: Axis, length: usize) -> bool {
        let Some(old_length) = self.sheet_length(sheet, axis) else {
            return false;
        };
        if length == old_length {
            return true;
        }

        let inserted = length > old_length;
        let (Ok(first), Ok(count)) = (
            u32::try_from(length.min(old_length)),
            u32::try_from(length.abs_diff(old_length)),
        ) else {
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
        if (!inserted && data.holds_cells_in(lines))
            || !self.begin_structural_edit(sheet, rows, columns)
        {
            return false;
        }

        let resized = self.sheets[sheet].shift_cells(lines, inserted).is_ok();
        for data in &mut self.sheets {
            data.formulas.mark_all_dirty();
        }

        if resized && !inserted {
            self.cut_items_at_end(sheet, LineShift::Remove(lines));
        }

        self.graph.invalidate();
        resized
    }

    /// Cuts tables, named ranges and pivots where the sheet lost its last lines.
    /// The formulas of names keep what they read, as in cells.
    fn cut_items_at_end(&mut self, sheet: SheetHandle, removed: LineShift) {
        self.bindings
            .tables
            .retain_mut(|table| table.sheet != sheet || move_table(table, removed));

        let changed = self.cut_named_ranges(removed, sheet);
        self.rebind_name_users(changed);
        self.shift_pivots(sheet, removed);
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
    ) {
        let cells_moved = !matches!(shift, LineShift::Move(_));
        let bindings = &self.bindings;
        let sheet_names = &self.sheet_names;

        for (formula_sheet, sheet) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            sheet.formulas.mark_all_dirty();
            if cells_moved && formula_sheet == edited_sheet {
                continue;
            }

            let names = NameScope::new(bindings, formula_sheet);
            let mut lost = LostSources::new(lost_cells, names.written(sheet_names));
            let edit = AxisEdit {
                shift,
                formula_sheet,
                edited_sheet,
            };
            let slots = &mut self.formula_slots;
            sheet
                .formulas
                .rewrite_entries(slots, |cell, entry| lost.follow(entry, &edit, names, cell));
        }
        self.drop_invalid_references();

        // A table's references followed the change in each formula tree, so
        // moving or removing the table here leaves no formula naming a removed
        // slot.
        self.bindings
            .tables
            .retain_mut(|table| table.sheet != edited_sheet || move_table(table, shift));

        let changed = self.follow_lines_in_names(shift, edited_sheet);
        self.rebind_name_users(changed);
        self.graph.invalidate();
    }

    /// Follow a block of cells that moves, in every formula and defined
    /// name of the workbook. The cells themselves move afterwards.
    pub(crate) fn move_cell_references(&mut self, edit: &CellMove) {
        for (formula_sheet, sheet) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            let names = NameScope::new(&self.bindings, formula_sheet);
            sheet
                .formulas
                .rewrite_entries(&mut self.formula_slots, |_, entry| {
                    entry.move_cells(names, edit);
                });
            sheet.formulas.mark_all_dirty();
        }

        let mut changed = Vec::new();
        self.move_named_cells(edit, &mut changed);
        self.rebind_name_users(changed);
    }

    /// Remove reference cells whose target an edit deleted.
    pub(crate) fn drop_invalid_references(&mut self) {
        for (handle, sheet) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            let invalid: Vec<_> = sheet
                .formulas
                .iter(&self.formula_slots)
                .filter_map(|(key, entry)| {
                    (entry.is_reference() && entry.reference_target(handle).is_none())
                        .then_some(key)
                })
                .collect();
            for key in invalid {
                sheet.formulas.remove(key, &mut self.formula_slots);
                clear_keeping_style(sheet, (key.0 as usize, key.1 as usize));
            }
        }
    }
}

/// Follows a change of the rows or columns of the table's sheet; `false` when
/// the change removes the table.
fn move_table(table: &mut Table, shift: LineShift) -> bool {
    let (first, last) = match shift.axis() {
        Axis::Row => (&mut table.row_start, &mut table.row_end),
        Axis::Column => (&mut table.col_start, &mut table.col_end),
    };
    if !carry_bounds(shift, first, last) {
        return false;
    }
    if shift.axis() == Axis::Row {
        return true;
    }

    table.columns.retain_mut(|column| {
        shift.carry_line(column.column).is_some_and(|moved| {
            column.column = moved;
            true
        })
    });
    swap_moved_columns(&mut table.columns);

    !table.columns.is_empty()
}

/// Puts the columns of a table in order after a move. Core refuses a move that
/// splits a table, so a move inside it only swaps two blocks next to each other.
fn swap_moved_columns(columns: &mut [TableColumn]) {
    let Some(second) = (1..columns.len()).find(|&at| columns[at].column < columns[at - 1].column)
    else {
        return;
    };

    let (lowest, highest) = (columns[second].column, columns[second - 1].column);
    let start = columns[..second].partition_point(|column| column.column < lowest);
    let end = second + columns[second..].partition_point(|column| column.column < highest);
    columns[start..end].rotate_left(second - start);
}

/// Empties the cell at `(row, column)` when the sheet has it, keeping its
/// style.
fn clear_keeping_style(sheet: &mut SheetData, (row, column): (usize, usize)) {
    if sheet.cells.contains_cell(row, column) {
        let style = sheet.cells.style_at(sheet.cells.index(row, column));
        let _ = sheet.write_cell(row, column, SourceCell::new(KIND_EMPTY, 0, style), None);
    }
}
