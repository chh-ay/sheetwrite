//! Bounded commit output for chart tracking, collected from existing pass work.

use wasm_bindgen::prelude::*;

use super::CellStore;
use crate::cells::CellStorage;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::graph::{DirtyRect, DirtySeeds};
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::types::KIND_EMPTY;

/// At most 80 KiB of rectangle coordinates; overflow requests a conservative refresh.
const MAX_RECTS: usize = 4096;
const RECT_WIDTH: usize = 5;
/// Seed rectangles up to this many cells are checked cell by cell; larger
/// block writes are reported whole, since checking them would cost a scan.
const CHECKED_SEED_CELLS: u64 = 64;

/// Reused flat half-open rectangles. Only stores with an attached tracker allocate it.
#[derive(Default)]
pub(crate) struct Recalculation {
    rects: Vec<u32>,
    overflow: bool,
}

/// Merges `rect` into `last` when both are on one sheet and share a column
/// span with touching or overlapping rows, or a row span with touching or
/// overlapping columns. Whether it did.
fn merge_rect(last: &mut [u32; RECT_WIDTH], rect: &[u32; RECT_WIDTH]) -> bool {
    if last[0] != rect[0] {
        return false;
    }
    if last[3..] == rect[3..] && last[1] <= rect[2] && rect[1] <= last[2] {
        last[1] = last[1].min(rect[1]);
        last[2] = last[2].max(rect[2]);
        return true;
    }
    if last[1..3] == rect[1..3] && last[3] <= rect[4] && rect[3] <= last[4] {
        last[3] = last[3].min(rect[3]);
        last[4] = last[4].max(rect[4]);
        return true;
    }
    false
}

impl Recalculation {
    /// Add one recomputed formula or changed spill/pivot cell.
    pub(crate) fn cell(&mut self, sheet: SheetHandle, row: u32, column: u32) {
        self.rect([sheet.raw(), row, row + 1, column, column + 1]);
    }

    /// Add a `[sheet, row_start, row_end, col_start, col_end]` half-open
    /// rectangle. It merges into the last rectangle when the two share a
    /// column span and their rows touch or overlap, or share a row span and
    /// their columns touch or overlap. Earlier rectangles are not scanned. A
    /// full report clears itself and marks overflow.
    pub(crate) fn rect(&mut self, rect: [u32; RECT_WIDTH]) {
        if self.overflow {
            return;
        }
        let previous = self.rects.last_chunk_mut::<RECT_WIDTH>();
        if previous.is_some_and(|last| merge_rect(last, &rect)) {
            return;
        }
        if self.rects.len() == MAX_RECTS * RECT_WIDTH {
            self.rects.clear();
            self.overflow = true;
        } else {
            self.rects.extend_from_slice(&rect);
        }
    }

    /// Report the sheet's dirty seeds before the pass clears them. A source
    /// write that cuts a spill marks the vacated cells dirty here, and they can
    /// lie outside the written rectangle. A seed that now holds a source value
    /// is a direct edit, which core matches itself, so only seeds that may be
    /// empty are reported: an unrelated literal edit then reports nothing.
    pub(crate) fn dirty_seeds(&mut self, sheet: SheetHandle, data: &SheetData) {
        match data.formulas.dirty_seeds() {
            DirtySeeds::All => self.rect([
                sheet.raw(),
                0,
                u32_from_usize(data.cells.row_count()),
                0,
                u32_from_usize(data.cells.n_cols()),
            ]),
            DirtySeeds::Cells(cells) => {
                let vacated = cells.filter(|&&(row, column)| {
                    let cell = DirtyRect {
                        row_start: row,
                        col_start: column,
                        row_end: row,
                        col_end: column,
                    };
                    may_be_vacated(&data.cells, cell)
                });
                for &(row, column) in vacated {
                    self.cell(sheet, row, column);
                }
            }
            DirtySeeds::Ranges(rects) => {
                let vacated = rects
                    .iter()
                    .filter(|&&rect| may_be_vacated(&data.cells, rect));
                for &rect in vacated {
                    self.rect([
                        sheet.raw(),
                        rect.row_start,
                        rect.row_end.saturating_add(1),
                        rect.col_start,
                        rect.col_end.saturating_add(1),
                    ]);
                }
            }
        }
    }

    fn reset(&mut self) {
        self.rects.clear();
        self.overflow = false;
    }

    /// Logical and retained collector bytes, including its boxed header.
    pub(crate) const fn bytes(&self) -> (usize, usize) {
        let header = size_of::<Self>();
        (
            header + self.rects.len() * 4,
            header + self.rects.capacity() * 4,
        )
    }
}

/// Whether the inclusive seed `rect` may hold a cell a cut spill vacated: a
/// large rectangle always may; a small one only when a cell has no source.
fn may_be_vacated(cells: &CellStorage, rect: DirtyRect) -> bool {
    let rows = u64::from(rect.row_end - rect.row_start) + 1;
    let columns = u64::from(rect.col_end - rect.col_start) + 1;
    if rows * columns > CHECKED_SEED_CELLS {
        return true;
    }
    (rect.col_start..=rect.col_end).any(|column| {
        let col_index = usize_from_u32(column);
        (rect.row_start..=rect.row_end).any(|row| {
            let row_index = usize_from_u32(row);
            !cells.contains_cell(row_index, col_index)
                || cells.source_kind_at(cells.index(row_index, col_index)) == KIND_EMPTY
        })
    })
}

#[wasm_bindgen]
impl CellStore {
    /// Enable bounded recalculation reporting while a chart tracker is attached.
    /// Disabling releases its storage. Enabling starts with an empty report.
    #[wasm_bindgen(js_name = setRecalculationTracking)]
    pub fn set_recalculation_tracking(&mut self, enabled: bool) {
        self.recalculation = enabled.then(|| Box::new(Recalculation::default()));
    }

    /// Rectangles waiting in the report: `-1` when tracking is off or the
    /// report overflowed (refresh conservatively), otherwise the count. Core
    /// asks this first so a commit with nothing to report crosses no array.
    #[wasm_bindgen(js_name = recalculatedRectCount)]
    #[must_use]
    pub fn recalculated_rect_count(&self) -> i32 {
        self.recalculation
            .as_deref()
            .filter(|changes| !changes.overflow)
            .map_or(-1, |changes| {
                i32::try_from(changes.rects.len().div_euclid(RECT_WIDTH)).unwrap_or(i32::MAX)
            })
    }

    /// Take `[sheet, row_start, row_end, col_start, col_end]` half-open rectangles
    /// accumulated since `beginMutation`, standalone `recompute` or `recomputeVolatile`.
    /// Includes selected formulas (even when their value stayed equal), changed
    /// spill/pivot cells and dirty source seeds, which also hold detached spill cells.
    /// Empty after overflow or with tracking off; check `recalculatedRectCount` first.
    /// Taking clears the report but retains its capacity for the next commit.
    #[wasm_bindgen(js_name = recalculatedRects)]
    pub fn recalculated_rects(&mut self) -> Vec<u32> {
        let Some(changes) = self.recalculation.as_deref_mut() else {
            return Vec::new();
        };
        let result = if changes.overflow {
            Vec::new()
        } else {
            changes.rects.clone()
        };
        changes.reset();
        result
    }
}

impl CellStore {
    /// Start the next tracked mutation without discarding its reusable capacity.
    pub(crate) fn reset_recalculation(&mut self) {
        if let Some(changes) = self.recalculation.as_deref_mut() {
            changes.reset();
        }
    }

    /// Append the pass's existing changed list, with no work when tracking is off.
    pub(crate) fn record_recalculated_cells(&mut self, sheet: SheetHandle, cells: &[(u32, u32)]) {
        if let Some(changes) = self.recalculation.as_deref_mut() {
            for &(row, column) in cells {
                changes.cell(sheet, row, column);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Recalculation, MAX_RECTS};
    use crate::convert::u32_from_usize;
    use crate::graph::DirtyRect;
    use crate::sheet_handle::SheetHandle;
    use crate::store::CellStore;

    #[test]
    fn reports_only_tracked_formula_work_and_releases_when_disabled() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 10);
        store.set_formula(sheet, 0, 1, "=A1*2", 0);
        store.set_number(sheet, 9, 3, 1.0, 0);
        store.recompute(sheet);
        assert_eq!(store.recalculated_rect_count(), -1);

        store.set_recalculation_tracking(true);
        store.begin_mutation();
        store.set_number(sheet, 9, 3, 2.0, 0);
        store.commit_sources();
        // Direct edits are classified by core; no formula reads this cell.
        assert_eq!(store.recalculated_rect_count(), 0);

        store.begin_mutation();
        store.set_number(sheet, 0, 0, 3.0, 0);
        store.commit_sources();
        let rects = store.recalculated_rects();
        // Only recomputed B1: the edited A1 holds a source value, which core matches itself.
        assert_eq!(rects, vec![sheet, 0, 1, 1, 2]);
        assert_eq!(store.recalculated_rect_count(), 0);

        store.set_recalculation_tracking(false);
        assert!(store.recalculation.is_none());
    }

    #[test]
    fn leaves_direct_edits_out_of_small_seed_rectangles() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 10);
        store.set_formula(sheet, 0, 1, "=A1*2", 0);
        store.recompute(sheet);
        store.set_recalculation_tracking(true);

        // Block writes seed rectangles instead of cells.
        store.begin_mutation();
        store.set_number(sheet, 9, 3, 2.0, 0);
        store.sheets[SheetHandle::from_raw(sheet)]
            .formulas
            .mark_dirty_rect(DirtyRect {
                row_start: 9,
                col_start: 3,
                row_end: 9,
                col_end: 3,
            });
        store.commit_sources();
        assert_eq!(store.recalculated_rects(), Vec::<u32>::new());

        // An emptied cell may be a vacated spill cell, so it is reported.
        store.begin_mutation();
        store.clear_cell(sheet, 9, 3, 0);
        store.sheets[SheetHandle::from_raw(sheet)]
            .formulas
            .mark_dirty_rect(DirtyRect {
                row_start: 9,
                col_start: 3,
                row_end: 9,
                col_end: 3,
            });
        store.commit_sources();
        assert_eq!(store.recalculated_rects(), vec![sheet, 9, 10, 3, 4]);
    }

    #[test]
    fn reports_cells_vacated_by_a_shrinking_spill() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(8, 4);
        store.set_number(sheet, 0, 0, 3.0, 0);
        store.set_formula(sheet, 1, 1, "=SEQUENCE(A1)", 0);
        store.recompute(sheet);
        store.set_recalculation_tracking(true);

        store.begin_mutation();
        store.set_number(sheet, 0, 0, 1.0, 0);
        store.commit_sources();
        let rects = store.recalculated_rects();
        assert!(rects.as_chunks::<5>().0.iter().any(|rect| rect[0] == sheet
            && rect[1] <= 2
            && rect[2] >= 4
            && rect[3] <= 1
            && rect[4] >= 2));
    }

    #[test]
    fn coalesces_runs_and_requests_a_conservative_refresh_on_overflow() {
        let mut report = Recalculation::default();
        report.cell(SheetHandle::from_raw(0), 1, 2);
        report.cell(SheetHandle::from_raw(0), 2, 2);
        assert_eq!(report.rects, vec![0, 1, 3, 2, 3]);

        for row in 0..=u32_from_usize(MAX_RECTS) {
            report.cell(SheetHandle::from_raw(1), row * 2, 0);
        }
        assert!(report.overflow);
        assert!(report.rects.is_empty());
    }
}
