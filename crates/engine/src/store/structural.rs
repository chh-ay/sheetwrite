//! Row and column inserts, removals and moves, and the reference rewrites
//! they cause in formulas, defined names and tables.

use super::*;
use crate::calc::{Axis, AxisChange, AxisEdit};
use crate::change::{Before, LostSources};
use crate::convert::u32_from_usize;

#[wasm_bindgen]
impl CellStore {
    /// Insert `count` rows at `at`. Returns `false` and changes nothing when
    /// the sheet is missing or cannot hold the rows.
    #[wasm_bindgen(js_name = addRows)]
    pub fn add_rows(&mut self, sheet: u32, at: usize, count: usize) -> bool {
        self.insert_lines(SheetHandle::from_raw(sheet), Axis::Row, at, count)
            .is_some()
    }

    /// Remove `count` rows from `at`, as many as the sheet has. Returns
    /// `false` and changes nothing when the sheet is missing or the edit is
    /// refused.
    #[wasm_bindgen(js_name = removeRows)]
    pub fn remove_rows(&mut self, sheet: u32, at: usize, count: usize) -> bool {
        self.remove_lines(SheetHandle::from_raw(sheet), Axis::Row, at, count)
            .is_some()
    }

    /// Insert `count` columns at `at`. Returns `false` and changes nothing
    /// when the sheet is missing or cannot hold the columns.
    #[wasm_bindgen(js_name = insertCols)]
    pub fn insert_cols(&mut self, sheet: u32, at: usize, count: usize) -> bool {
        self.insert_lines(SheetHandle::from_raw(sheet), Axis::Col, at, count)
            .is_some()
    }

    /// Remove `count` columns from `at`, as many as the sheet has. Returns
    /// `false` and changes nothing when the sheet is missing or the edit is
    /// refused.
    #[wasm_bindgen(js_name = removeCols)]
    pub fn remove_cols(&mut self, sheet: u32, at: usize, count: usize) -> bool {
        self.remove_lines(SheetHandle::from_raw(sheet), Axis::Col, at, count)
            .is_some()
    }
}

impl CellStore {
    /// Inserts `count` blank rows or columns at `at`, or at the sheet's end
    /// when `at` is past it. Returns what removing them again would not
    /// restore; `None`, changing nothing, when the sheet is missing or cannot
    /// hold them.
    pub(crate) fn insert_lines(
        &mut self,
        sheet: SheetHandle,
        axis: Axis,
        at: usize,
        count: usize,
    ) -> Option<Before> {
        let length = self.sheet_length(sheet, axis)?;
        let new_length = length.checked_add(count)?;
        let delta = i64::try_from(count).ok()?;
        self.shift_lines(sheet, axis, (at.min(length), delta), new_length)
    }

    /// Removes `count` rows or columns from `at`, as many as the sheet has.
    /// Returns what inserting them again would not restore, apart from the
    /// removed cells; `None`, changing nothing, when the sheet is missing or
    /// the edit is refused.
    pub(crate) fn remove_lines(
        &mut self,
        sheet: SheetHandle,
        axis: Axis,
        at: usize,
        count: usize,
    ) -> Option<Before> {
        let length = self.sheet_length(sheet, axis)?;
        let removed = count.min(length.saturating_sub(at));
        let delta = i64::try_from(removed).ok()?;
        self.shift_lines(sheet, axis, (at, -delta), length - removed)
    }

    fn sheet_length(&self, sheet: SheetHandle, axis: Axis) -> Option<usize> {
        let cells = &self.sheets.get(sheet.index())?.cells;
        Some(match axis {
            Axis::Row => cells.row_count(),
            Axis::Col => cells.n_cols(),
        })
    }

    /// Runs an insert or removal whose sizes [`Self::insert_lines`] or
    /// [`Self::remove_lines`] has checked against the sheet.
    fn shift_lines(
        &mut self,
        sheet: SheetHandle,
        axis: Axis,
        (at, delta): (usize, i64),
        new_length: usize,
    ) -> Option<Before> {
        if delta == 0 {
            return Some(Before::default());
        }
        let cells = &self.sheets[sheet].cells;
        let (rows, columns) = match axis {
            Axis::Row => (new_length, cells.n_cols()),
            Axis::Col => (cells.row_count(), new_length),
        };
        if !self.begin_structural_edit(sheet, rows, columns) {
            return None;
        }

        let at = u32_from_usize(at);
        let mut before = Before::default();
        let names = NameScope::new(&self.bindings, sheet);
        let data = &mut self.sheets[sheet];
        let mut lost = LostSources::new(&mut before.cells, names.written(&self.sheet_names));
        let shifted =
            data.shift_lines(axis, (at, delta), names, &mut self.formula_slots, &mut lost);
        if shifted.is_err() {
            // Memory ran out: the cells and formulas stay where they were, but
            // the spills they showed are detached.
            data.formulas.mark_all_dirty();
            return None;
        }

        self.follow_lines(sheet, axis, AxisChange::Shift { at, delta }, &mut before);
        self.shift_pivots(sheet, pivot_axis(axis), at, delta);
        Some(before)
    }

    /// Follow `block` (`from`, `count`, `to`) rows or, with `columns`,
    /// columns of `edited_sheet` that move, in every formula, defined name
    /// and table of the workbook. The cells themselves move afterwards.
    /// Returns what moving them back would not restore.
    pub(crate) fn move_references(
        &mut self,
        edited_sheet: SheetHandle,
        columns: bool,
        (from, count, to): (u32, u32, u32),
    ) -> Before {
        let axis = if columns { Axis::Col } else { Axis::Row };
        let mut before = Before::default();
        let change = AxisChange::Move { from, count, to };
        self.follow_lines(edited_sheet, axis, change, &mut before);

        // Saved pivot output and pivot sources move as a delete where the
        // block was and an insert where it lands; core sends the moved
        // definitions again.
        self.shift_pivots(edited_sheet, pivot_axis(axis), from, -i64::from(count));
        self.shift_pivots(edited_sheet, pivot_axis(axis), to, i64::from(count));
        before
    }

    /// Checks that the sheet can take its new size, and moves a dense sheet
    /// to local pages when the new size passes the dense-cell limit. Then
    /// detaches spills and drops calculated values, which the edit moves.
    /// Returns `false`, changing nothing, when the new size passes the
    /// local-cell limit or the move to local pages fails.
    fn begin_structural_edit(&mut self, sheet: SheetHandle, rows: usize, columns: usize) -> bool {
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

    /// Follows a change of the rows or columns of `edited_sheet` in every
    /// formula, defined name and table of the workbook. The formulas of the
    /// edited sheet follow an insert or removal as they move with their cells,
    /// so only those of the other sheets are left; a move finds every formula
    /// still at its cell. Adds what the change back would not restore to
    /// `before`.
    fn follow_lines(
        &mut self,
        edited_sheet: SheetHandle,
        axis: Axis,
        change: AxisChange,
        before: &mut Before,
    ) {
        let cells_moved = matches!(change, AxisChange::Shift { .. });
        for (formula_sheet, sheet) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            if !(cells_moved && formula_sheet == edited_sheet) {
                let names = NameScope::new(&self.bindings, formula_sheet);
                let mut lost =
                    LostSources::new(&mut before.cells, names.written(&self.sheet_names));
                let edit = AxisEdit {
                    axis,
                    change,
                    formula_sheet,
                    edited_sheet,
                };
                sheet
                    .formulas
                    .rewrite_entries(&mut self.formula_slots, |cell, entry| {
                        lost.follow(entry, &edit, names, cell);
                    });
            }
            sheet.formulas.mark_all_dirty();
        }
        self.drop_invalid_references();

        // A table's references followed the change in each formula tree, so
        // moving or removing the table here leaves no formula naming a removed
        // slot.
        self.bindings.tables.retain_mut(|table| {
            if table.sheet != edited_sheet {
                return true;
            }
            let original = table.clone();
            let kept = move_table(table, axis, change);
            let mut back = table.clone();
            if !kept || !move_table(&mut back, axis, change.reversed()) || back != original {
                before.tables.push(original);
            }
            kept
        });

        let changed = self.follow_lines_in_names(axis, change, edited_sheet, &mut before.names);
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

const fn pivot_axis(axis: Axis) -> pivot_output::ShiftAxis {
    match axis {
        Axis::Row => pivot_output::ShiftAxis::Rows,
        Axis::Col => pivot_output::ShiftAxis::Cols,
    }
}

/// Follows a change of the rows or columns of the table's sheet; `false` when
/// the change removes the table.
fn move_table(table: &mut Table, axis: Axis, change: AxisChange) -> bool {
    let (start, end) = match axis {
        Axis::Row => (&mut table.row_start, &mut table.row_end),
        Axis::Col => (&mut table.col_start, &mut table.col_end),
    };
    let Some(span) = change.span((*start, *end)) else {
        return false;
    };
    (*start, *end) = span;
    if matches!(axis, Axis::Row) {
        return true;
    }

    table.columns.retain_mut(|column| {
        change.index(column.column).is_some_and(|moved| {
            column.column = moved;
            true
        })
    });
    // Core refuses a move that splits a table, so its columns only change
    // places among themselves.
    table.columns.sort_unstable_by_key(|column| column.column);
    !table.columns.is_empty()
}

/// Empties the cell at `(row, column)` when the sheet has it, keeping its
/// style.
fn clear_keeping_style(sheet: &mut SheetData, (row, column): (usize, usize)) {
    if sheet.cells.contains_cell(row, column) {
        let style = sheet.cells.style_at(sheet.cells.index(row, column));
        let _ = sheet.write_cell(row, column, SourceCell::new(KIND_EMPTY, 0, style), None);
    }
}
