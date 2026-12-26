//! In Excel a sheet has room for every spill. Here a sheet has the size of its data, and how far a
//! spill reaches is known only after its formula was calculated, so the sheet grows then.

use super::reach::BLANK_CELLS_MAX;
use super::sheet_size::SheetSize;
use crate::convert::usize_from_u32;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::CellKey;

/// A spill with room can feed another one that then needs room too.
const ROUNDS_MAX: usize = 16;

impl CellStore {
    /// Gives each spill its room, as Excel does, and the names of the sheets where one needs more
    /// than fits in memory. Its `#SPILL!` is then not Excel's result.
    #[must_use]
    pub fn make_room_for_spills(&mut self) -> Vec<String> {
        let sheets: Vec<_> = SheetHandle::all(&self.sheets).collect();
        let short = make_room_for_spills(self, &sheets).into_iter();
        short
            .map(|index| self.tabs.names()[sheets[index]].clone())
            .collect()
    }
}

/// Gives each spill its room as long as all sheets together get few blank cells for it. A spill
/// that needs more keeps its `#SPILL!`, and the place of its sheet in `sheets` is returned.
pub(super) fn make_room_for_spills(store: &mut CellStore, sheets: &[SheetHandle]) -> Vec<usize> {
    let mut spare = BLANK_CELLS_MAX;
    let mut loop_results = None;
    for _ in 0..ROUNDS_MAX {
        let mut has_grown = false;
        for &sheet in sheets {
            let (needed, added) = size_with_spills(&store.sheets[sheet], spare);
            if added == 0 {
                continue;
            }

            let results = loop_results.get_or_insert_with(|| results_of_loops(store));
            if grow(store, sheet, needed, results) {
                spare -= added;
                has_grown = true;
            }
        }

        if !has_grown {
            break;
        }

        store.keeping_circular_values(CellStore::recompute_changed);
    }

    let is_short = |index: &usize| {
        let data = &store.sheets[sheets[*index]];
        !data.spills_without_room().is_empty()
    };
    (0..sheets.len()).filter(is_short).collect()
}

fn size_with_spills(data: &SheetData, spare: usize) -> (SheetSize, usize) {
    let size = size_of(data);
    let mut needed = size;
    for range in data.spills_without_room() {
        let mut larger = needed;
        larger.reach(range.row_end, range.col_end);
        if larger.cells() - size.cells() <= spare {
            needed = larger;
        }
    }

    (needed, needed.cells() - size.cells())
}

fn grow(
    store: &mut CellStore,
    sheet: SheetHandle,
    needed: SheetSize,
    results: &[LoopResult],
) -> bool {
    let has_grown = store.resize_rows(sheet.raw(), needed.rows)
        && store.resize_columns(sheet.raw(), needed.columns);
    if !has_grown {
        return false;
    }

    for (cell, result) in results.iter().filter(|(cell, _)| cell.0 == sheet) {
        let (row, column) = cell.1;
        let at = (usize_from_u32(row), usize_from_u32(column));
        store.show_saved_value(sheet, at, *result);
    }

    true
}

type LoopResult = ((SheetHandle, CellKey), (u8, u64));

/// What circular formulas and those that read one show. A sheet that grows forgets it, and they
/// can't calculate it again.
fn results_of_loops(store: &mut CellStore) -> Vec<LoopResult> {
    if store.circular_references().is_empty() {
        return Vec::new();
    }

    let numbers = store.always_calculated_cells();
    let (cells, _) = numbers.as_chunks::<3>();
    let results = cells.iter().map(|&[raw_sheet, row, column]| {
        let sheet = SheetHandle::from_raw(raw_sheet);
        let at = (usize_from_u32(row), usize_from_u32(column));
        let result = store.sheets[sheet].resolved_cell(at.0, at.1, &store.formula_slots);
        ((sheet, (row, column)), result)
    });
    results.collect()
}

const fn size_of(data: &SheetData) -> SheetSize {
    SheetSize {
        rows: data.cells.row_count(),
        columns: data.cells.n_cols(),
    }
}
