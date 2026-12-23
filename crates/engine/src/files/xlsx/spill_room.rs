//! In Excel a sheet has room for every spill. Here a sheet has the size of its data, and how far a
//! spill reaches is known only after its formula was calculated, so the sheet grows then.

use super::reach::BLANK_CELLS_MAX;
use super::sheet_size::SheetSize;
use super::LoadProblem;
use crate::convert::usize_from_u32;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::CellKey;

/// A spill with room can feed another one that then needs room too.
const ROUNDS_MAX: usize = 16;

/// Gives each spill its room as long as all sheets together get few blank cells for it. A spill
/// that needs more keeps its `#SPILL!`.
pub(super) fn make_room_for_spills(
    store: &mut CellStore,
    sheets: &[SheetHandle],
    problems: &mut Vec<LoadProblem>,
) {
    let mut spare = BLANK_CELLS_MAX;
    let mut loop_results = None;
    for _ in 0..ROUNDS_MAX {
        let mut has_grown = false;
        for &sheet in sheets {
            let size = size_of(&store.sheets[sheet]);
            let mut needed = size;
            for range in store.sheets[sheet].spills_without_room() {
                let mut larger = needed;
                larger.reach(range.row_end, range.col_end);
                if larger.cells() - size.cells() <= spare {
                    needed = larger;
                }
            }

            let added = needed.cells() - size.cells();
            if added == 0 {
                continue;
            }

            let results = loop_results.get_or_insert_with(|| results_of_loops(store));
            if store.resize_rows(sheet.raw(), needed.rows)
                && store.resize_columns(sheet.raw(), needed.columns)
            {
                spare -= added;
                has_grown = true;
                for (cell, result) in results.iter().filter(|(cell, _)| cell.0 == sheet) {
                    let (row, column) = cell.1;
                    let at = (usize_from_u32(row), usize_from_u32(column));
                    store.show_saved_value(sheet, at, *result);
                }
            }
        }

        if !has_grown {
            break;
        }

        store.keeping_circular_values(CellStore::recompute_changed);
    }

    let is_short = |sheet: &&SheetHandle| !store.sheets[**sheet].spills_without_room().is_empty();
    let short = sheets.iter().filter(is_short);
    problems.extend(short.map(|sheet| LoadProblem::SpillRoom(store.tabs.names()[*sheet].clone())));
}

type LoopResult = ((SheetHandle, CellKey), (u8, u64));

/// What circular formulas and those that read one show. A sheet that grows forgets it, and they
/// can't calculate it again.
fn results_of_loops(store: &mut CellStore) -> Vec<LoopResult> {
    if store.circular_references().is_empty() {
        return Vec::new();
    }

    let cells = store.always_calculated_cells();
    let results = cells.chunks_exact(3).map(|cell| {
        let (sheet, at) = (SheetHandle::from_raw(cell[0]), (cell[1], cell[2]));
        let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
        let data = &store.sheets[sheet];
        (
            (sheet, at),
            data.resolved_cell(row, column, &store.formula_slots),
        )
    });
    results.collect()
}

fn size_of(data: &SheetData) -> SheetSize {
    SheetSize {
        rows: data.cells.row_count(),
        columns: data.cells.n_cols(),
    }
}
