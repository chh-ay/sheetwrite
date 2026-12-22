//! Array formulas entered with Ctrl+Shift+Enter: giving a formula its area,
//! and finding the arrays that an edit would change in part.

use sheetwrite_base::{partly_edited_array, Area, CellPos, Col, Row};

use super::*;
use crate::convert::usize_from_u32;

impl CellStore {
    /// Makes the formula in the cell an array formula that fills `rows` ×
    /// `columns` cells from there on and never spills. Returns `false`,
    /// changing nothing, when the cell has no formula or the area does not
    /// fit on the sheet.
    pub fn set_array_area(
        &mut self,
        sheet: u32,
        row: usize,
        column: usize,
        rows: u32,
        columns: u32,
    ) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        let Some(key) = cell_key(row, column) else {
            return false;
        };
        let at = AbsCellKey::from_local(handle, key);
        let fits = self.sheets.get(handle.index()).is_some_and(|data| {
            let last_row = row.checked_add(usize_from_u32(rows).wrapping_sub(1));
            let last_column = column.checked_add(usize_from_u32(columns).wrapping_sub(1));
            rows > 0
                && columns > 0
                && last_row.is_some_and(|last| last < data.cells.row_count())
                && last_column.is_some_and(|last| last < data.cells.n_cols())
        });
        let source = self
            .formula_id(at)
            .and_then(|id| self.formula_slots.get(id))
            .map(|entry| entry.source(&self.written_names()).into_owned());
        let Some(text) = source.filter(|_| fits) else {
            return false;
        };

        let entry = self.parse_array_formula(&text, at, Some(ArraySize { rows, columns }));
        self.replace_bound_formula(at, entry);
        true
    }

    /// The array formulas of `sheet` that were entered with Ctrl+Shift+Enter:
    /// the first row, first column, last row and last column of each.
    pub fn array_areas(&self, sheet: u32) -> Vec<u32> {
        let handle = SheetHandle::from_raw(sheet);
        self.formula_slots
            .arrays()
            .filter_map(|id| self.array_on(handle, id))
            .flat_map(corners_of)
            .collect()
    }

    /// The array over several cells that an edit of the areas `edited` would
    /// change only in part, which Excel refuses. Each area is its first row,
    /// first column, last row and last column, and so is the answer; it is
    /// empty when the edit is allowed.
    pub fn partly_edited_array(&self, sheet: u32, edited: &[u32]) -> Vec<u32> {
        let handle = SheetHandle::from_raw(sheet);
        let (areas, _) = edited.as_chunks::<4>();
        let edited_areas: Vec<Area> = areas.iter().filter_map(|&corners| area(corners)).collect();

        let arrays = self
            .formula_slots
            .arrays()
            .filter_map(|id| self.array_on(handle, id));
        partly_edited_array(arrays, &edited_areas)
            .map_or_else(Vec::new, |array| corners_of(array).to_vec())
    }

    /// The cells the array formula `id` fills, when it is on `sheet`.
    fn array_on(&self, sheet: SheetHandle, id: FormulaId) -> Option<Area> {
        let at = self.formula_slots.location(id)?;
        let size = self.formula_slots.get(id)?.array_size()?;
        if at.sheet != sheet {
            return None;
        }

        area([
            at.row,
            at.column,
            at.row + size.rows - 1,
            at.column + size.columns - 1,
        ])
    }
}

fn corners_of(area: Area) -> [u32; 4] {
    let (first, last) = (area.first(), area.last());
    [
        first.row.index(),
        first.col.index(),
        last.row.index(),
        last.col.index(),
    ]
}

fn area([first_row, first_column, last_row, last_column]: [u32; 4]) -> Option<Area> {
    let cell = |row, column| {
        Some(CellPos {
            row: Row::new(row)?,
            col: Col::new(column)?,
        })
    };

    Some(Area::new(
        cell(first_row, first_column)?,
        cell(last_row, last_column)?,
    ))
}
