//! Pivot output, placed as spill state owned by the anchor.
//!
//! The engine computes output from its caches (`pivots.rs`). It is spill
//! state, so source cells, formulas and other spills block it with `#SPILL!`
//! at the anchor, and clearing the blocker places it again.

use std::borrow::Borrow;

use super::CellStore;
use crate::eval::calculated_slot;
use crate::graph::{DirtyRect, DirtySeeds};
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::spill::{spill_ownership_within_budget, SpillRange, VacatedSpill};
use crate::types::{CellKey, FormulaError, FormulaResult, StringStorage, Value, KIND_EMPTY};

/// Output cells one pivot may fill; more gives `#NUM!`.
pub(crate) const MAX_PIVOT_OUTPUT_CELLS: usize = 1_000_000;

/// The axis of a row or column insert or delete that moves pivot anchors
/// and sources.
#[derive(Clone, Copy)]
pub(crate) enum ShiftAxis {
    Rows,
    Cols,
}

/// Writes `value` as the calculated value of a pivot anchor. An anchor that
/// holds a source or a formula keeps it. Returns whether the value changed.
fn set_anchor_value(
    data: &mut SheetData,
    strings: &mut StringStorage,
    anchor: CellKey,
    value: &Value,
) -> bool {
    let (row, column) = (anchor.0 as usize, anchor.1 as usize);
    if !data.cells.contains_cell(row, column) || data.formulas.contains(anchor) {
        return false;
    }
    let index = data.cells.index(row, column);
    if data.cells.source_kind_at(index) != KIND_EMPTY {
        return false;
    }
    let slot = calculated_slot(strings, value);
    if data.cells.calculated_cell_at(index) == Some(slot) {
        return false;
    }
    assert!(
        data.cells.set_derived(index, slot.0, slot.1),
        "calculated overlay allocation failed"
    );
    true
}

/// Whether the dirty cells of a finished pass cut `attempt`: a write inside
/// it that the output does not own, so the output must be placed again.
/// A dirty rectangle that meets `attempt`, or a whole-sheet dirty state,
/// always counts as a cut.
pub(super) fn attempt_cut(data: &SheetData, attempt: SpillRange, installed: bool) -> bool {
    let cut = |cell: CellKey| {
        attempt.contains(cell) && (!installed || data.spill.owner(cell) != Some(attempt.anchor))
    };
    match data.formulas.dirty_seeds() {
        DirtySeeds::All => true,
        DirtySeeds::Cells(mut cells) => cells.any(|&cell| cut(cell)),
        DirtySeeds::Ranges(rects) => rects.iter().any(|rect| {
            rect.intersects(DirtyRect {
                row_start: attempt.anchor.0,
                col_start: attempt.anchor.1,
                row_end: attempt.row_end,
                col_end: attempt.col_end,
            })
        }),
    }
}

/// Shifts the anchor coordinate `index` for an insert (`delta > 0`) or a
/// delete at `at`. An anchor whose row or column is deleted moves to the
/// first surviving one at the deletion, as core moves it.
pub(super) fn shift_anchor(index: u32, at: u32, delta: i64, extent_after: usize) -> u32 {
    if index < at {
        return index;
    }
    if delta >= 0 {
        return index.saturating_add(delta as u32);
    }
    let count = (-delta) as u32;
    if index - at >= count {
        index - count
    } else {
        at.min(extent_after.saturating_sub(1) as u32)
    }
}

/// What placing a pivot's output did.
pub(super) struct OutputPlacement {
    /// The cells whose value changed, and anchors the vacated cells may unblock.
    pub(super) changed: Vec<CellKey>,
    /// Whether the output was placed, or why not.
    pub(super) placed: FormulaResult<()>,
}

impl CellStore {
    /// Clears the output of the pivot at `range.anchor`, then admits and
    /// installs `range` with `value_at(offset)` row-major, as a formula
    /// spill does.
    pub(super) fn place_pivot_output<V: Borrow<Value>>(
        &mut self,
        owner: SheetHandle,
        range: SpillRange,
        value_at: impl Fn(usize) -> V,
    ) -> OutputPlacement {
        let anchor = range.anchor;
        let current_owner_cells = self.sheets.iter().try_fold(0usize, |total, data| {
            total.checked_add(data.spill.owner_count())
        });
        let data = &mut self.sheets[owner];
        if !data
            .cells
            .contains_cell(anchor.0 as usize, anchor.1 as usize)
        {
            return OutputPlacement {
                changed: Vec::new(),
                placed: Err(FormulaError::Ref),
            };
        }

        let mut vacated_spill = VacatedSpill::default();
        let vacated_range = data
            .spill
            .vacate(anchor, &mut data.cells, &mut vacated_spill);
        let mut changed: Vec<CellKey> = Vec::new();
        if let Some(vacated) = vacated_range.filter(|&vacated| vacated != range) {
            changed.extend(data.spill.anchors_colliding_with(anchor, vacated));
        }
        let vacated_cells = |changed: &mut Vec<CellKey>| {
            changed.extend(vacated_spill.cleared_outside(None));
        };

        // An anchor that holds a value or formula cannot show the output.
        let anchor_index = data.cells.index(anchor.0 as usize, anchor.1 as usize);
        if data.formulas.contains(anchor) || data.cells.source_kind_at(anchor_index) != KIND_EMPTY {
            vacated_cells(&mut changed);
            return OutputPlacement {
                changed,
                placed: Err(FormulaError::Spill),
            };
        }
        if let Err(error) = data.spill.admit(range, &mut data.cells, &data.formulas) {
            vacated_cells(&mut changed);
            return OutputPlacement {
                changed,
                placed: Err(error),
            };
        }

        let cells = range.cells();
        let within_budget = current_owner_cells
            .map(|total| total - vacated_spill.owned_cells().min(total))
            .and_then(|total| total.checked_add(cells))
            .is_some_and(|owners| {
                owners <= self.spill_owner_cell_limit && spill_ownership_within_budget(owners)
            });
        if !within_budget || !data.spill.reserve(range, &mut data.cells) {
            data.spill.compact(&mut data.cells);
            vacated_cells(&mut changed);
            return OutputPlacement {
                changed,
                placed: Err(FormulaError::Num),
            };
        }

        // The anchor is the range's first cell. Listing it just before the
        // row-major body keeps the output cells in ascending order, so the
        // dirty list can take them without sorting.
        let strings = &mut self.strings;
        if set_anchor_value(data, strings, anchor, value_at(0).borrow()) {
            changed.push(anchor);
        }
        let mut written = data
            .spill
            .reinstall(range, &mut data.cells, &vacated_spill, |offset| {
                calculated_slot(strings, value_at(offset).borrow())
            });
        changed.append(&mut written);
        changed.extend(vacated_spill.cleared_outside(Some(range)));
        OutputPlacement {
            changed,
            placed: Ok(()),
        }
    }

    /// Shows `error` at `anchor` and keeps `attempt` (or the anchor cell)
    /// registered, so clearing a blocker or the anchor retries it. Returns
    /// whether a cell changed, and the registered attempt: `None` when the
    /// anchor lies outside the sheet.
    pub(super) fn show_output_error(
        &mut self,
        owner: SheetHandle,
        anchor: CellKey,
        error: FormulaError,
        attempt: Option<SpillRange>,
    ) -> (bool, Option<SpillRange>) {
        let data = &self.sheets[owner];
        if !data
            .cells
            .contains_cell(anchor.0 as usize, anchor.1 as usize)
        {
            return (false, None);
        }

        let mut changed = self.vacate_pivot(owner, anchor);
        let data = &mut self.sheets[owner];
        // The anchor is inside the sheet, so its one-cell range exists.
        let range = attempt.or_else(|| SpillRange::new(anchor, 1, 1));
        if let Some(registered) = range {
            data.spill.register_attempt(registered);
        }
        if set_anchor_value(data, &mut self.strings, anchor, &Value::Error(error)) {
            // Before the cleared cells, which `clear` lists row-major after
            // the anchor, so the dirty list takes them without sorting.
            changed.insert(0, anchor);
        }
        (self.mark_pivot_cells_dirty(owner, changed), range)
    }

    /// Removes the installed output of the pivot at `anchor`, but not its
    /// anchor value. Returns the cleared cells and the anchors they may
    /// unblock.
    fn vacate_pivot(&mut self, owner: SheetHandle, anchor: CellKey) -> Vec<CellKey> {
        let data = &mut self.sheets[owner];
        let vacated_range = data.spill.installed(anchor);
        let mut changed = data.spill.clear(anchor, &mut data.cells);
        if let Some(vacated) = vacated_range {
            changed.extend(data.spill.anchors_colliding_with(anchor, vacated));
        }
        changed
    }

    /// Removes a deleted pivot's output, attempt and anchor value.
    pub(super) fn remove_pivot_output(&mut self, owner: SheetHandle, anchor: CellKey) {
        let mut changed = self.vacate_pivot(owner, anchor);
        let data = &mut self.sheets[owner];
        data.spill.forget(anchor, &mut data.cells);
        let (row, column) = (anchor.0 as usize, anchor.1 as usize);
        if data.cells.contains_cell(row, column) && !data.formulas.contains(anchor) {
            let index = data.cells.index(row, column);
            if data.cells.source_kind_at(index) == KIND_EMPTY
                && data.cells.calculated_cell_at(index).is_some()
            {
                data.cells.remove_calculated(index);
                // First, as in `show_output_error`.
                changed.insert(0, anchor);
            }
        }
        self.mark_pivot_cells_dirty(owner, changed);
    }

    /// Marks changed output cells dirty so the formulas reading them, and
    /// pivots whose source holds them, update. Returns whether any changed.
    /// The pass that follows reports them to chart tracking as dirty seeds:
    /// output cells have no source value, so the report lists each one once.
    pub(super) fn mark_pivot_cells_dirty(
        &mut self,
        owner: SheetHandle,
        changed: Vec<CellKey>,
    ) -> bool {
        let any = !changed.is_empty();
        self.sheets[owner].formulas.mark_cells_dirty(changed);
        any
    }
}
