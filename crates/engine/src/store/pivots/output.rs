//! Pivot output is spill state owned by the anchor: other cells and spills
//! block it with `#SPILL!`, and clearing the blocker places it again.

use std::borrow::Borrow;
use std::rc::Rc;

use super::Pivot;
use crate::convert::u32_from_usize;
use crate::eval::calculated_slot;
use crate::graph::{DirtyRect, DirtySeeds};
use crate::pivot::{PivotCache, PivotLayout};
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::spill::{SpillRange, VacatedSpill};
use crate::store::model_layout::LaidOutPivot;
use crate::store::CellStore;
use crate::types::{
    AbsCellKey, CellKey, FormulaError, FormulaResult, StringStorage, Value, KIND_EMPTY,
};
use sheetwrite_base::LineShift;

/// An anchor that holds a source or a formula keeps it. Returns whether the value changed.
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

/// Whether something was written inside `attempt` that the output does not own, so the output must
/// be placed again. A dirty rectangle that meets `attempt`, or a whole-sheet dirty state, always
/// counts.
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

/// An anchor whose line is deleted moves to the first one left at the deletion, as core moves it.
pub(super) fn shift_anchor(index: u32, shift: LineShift, length_after: usize) -> u32 {
    shift.carry_line(index).unwrap_or_else(|| {
        let (LineShift::Insert(lines) | LineShift::Remove(lines)) = shift else {
            return index;
        };
        let last_line = u32_from_usize(length_after.saturating_sub(1));
        lines.first().min(last_line)
    })
}

pub(super) struct OutputPlacement {
    /// The cells whose value changed, and anchors the vacated cells may unblock.
    pub(super) changed: Vec<CellKey>,
    pub(super) placed: FormulaResult<()>,
}

impl CellStore {
    /// Places the cells as a formula spill does. `value_at(offset)` is row-major.
    pub(super) fn place_pivot_output<V: Borrow<Value>>(
        &mut self,
        owner: SheetHandle,
        range: SpillRange,
        value_at: impl Fn(usize) -> V,
    ) -> OutputPlacement {
        let anchor = range.anchor;
        let held = self.sheets[owner].spill.installed(anchor);
        let freed = held.map_or(0, SpillRange::cells);
        let has_room = self.has_room_for_spill(range.cells(), freed);
        let meets_merge = self.spill_meets_merge(owner, range);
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
        let admitted = if meets_merge {
            data.spill.refuse(range, &mut data.cells);
            Err(FormulaError::Spill)
        } else {
            data.spill.admit(range, &mut data.cells, &data.formulas)
        };
        if let Err(error) = admitted {
            vacated_cells(&mut changed);
            return OutputPlacement {
                changed,
                placed: Err(error),
            };
        }

        if !has_room || !data.spill.reserve(range, &mut data.cells) {
            data.spill.compact(&mut data.cells);
            vacated_cells(&mut changed);
            return OutputPlacement {
                changed,
                placed: Err(FormulaError::Num),
            };
        }

        // The anchor just before the row-major body keeps the cells in ascending order, so the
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

    /// Keeps `attempt` (or the anchor cell) registered, so clearing a blocker or the anchor retries
    /// it. Returns whether a cell changed, and the registered attempt: `None` when the anchor lies
    /// outside the sheet.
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
        let range = attempt.or_else(|| SpillRange::new(anchor, 1, 1));
        if let Some(registered) = range {
            data.spill.register_attempt(registered);
        }
        if set_anchor_value(data, &mut self.strings, anchor, &Value::Error(error)) {
            // The anchor goes before the cleared cells, so the dirty list takes them without
            // sorting.
            changed.insert(0, anchor);
        }
        (self.mark_pivot_cells_dirty(owner, changed), range)
    }

    /// The anchor keeps its value. Returns the cleared cells and the anchors they may unblock.
    fn vacate_pivot(&mut self, owner: SheetHandle, anchor: CellKey) -> Vec<CellKey> {
        let data = &mut self.sheets[owner];
        let vacated_range = data.spill.installed(anchor);
        let mut changed = data.spill.clear(anchor, &mut data.cells);
        if let Some(vacated) = vacated_range {
            changed.extend(data.spill.anchors_colliding_with(anchor, vacated));
        }
        changed
    }

    /// Removes its attempt and anchor value too.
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

    /// The formulas and pivots that read the cells update. Returns whether any changed. The pass
    /// that follows reports them to chart tracking: output cells have no source value, so the
    /// report lists each one once.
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

impl CellStore {
    /// Places the cells, then writes its measure values, which the cache's output leaves blank.
    /// Returns whether a cell changed.
    pub(super) fn install_pivot_output(
        &mut self,
        owner: SheetHandle,
        pivot: &mut Pivot,
        laid_out: LaidOutPivot,
        range: SpillRange,
    ) -> bool {
        let Some(cache) = pivot.calculation.cache.as_ref() else {
            return self.refuse_pivot_place(owner, pivot, FormulaError::Ref, None);
        };

        let LaidOutPivot { layout, measures } = laid_out;
        let OutputPlacement { changed, placed } =
            self.place_pivot_output(owner, range, |offset| cache.cell(&layout, offset));
        pivot.attempt = Some(range);
        match placed {
            Ok(()) => {
                let columns = layout.columns;
                pivot.layout = Some(Rc::new(layout));
                let placed_changed = self.mark_pivot_cells_dirty(owner, changed);
                let anchor = pivot.saved.anchor;
                let values = measures.into_iter().map(|cell| (cell.offset, cell.value));
                self.write_pivot_values(owner, anchor, columns, values) || placed_changed
            }
            Err(error) => {
                let vacated = self.mark_pivot_cells_dirty(owner, changed);
                self.refuse_pivot_place(owner, pivot, error, Some(range)) || vacated
            }
        }
    }

    pub(super) fn write_pivot_cells(
        &mut self,
        at: AbsCellKey,
        cache: &PivotCache,
        layout: &PivotLayout,
        offsets: &[usize],
    ) -> bool {
        // The anchor shows a caption that only a new layout changes.
        debug_assert!(!offsets.contains(&0), "a changed offset at the anchor");

        let values = offsets
            .iter()
            .map(|&offset| (offset, cache.cell(layout, offset)));
        self.write_pivot_values(at.sheet, at.local(), layout.columns, values)
    }

    fn write_pivot_values(
        &mut self,
        owner: SheetHandle,
        anchor: CellKey,
        columns: usize,
        values: impl IntoIterator<Item = (usize, Value)>,
    ) -> bool {
        let data = &mut self.sheets[owner];
        let mut changed = Vec::new();
        for (offset, value) in values {
            let cell = (
                anchor.0 + offset.div_euclid(columns) as u32,
                anchor.1 + (offset % columns) as u32,
            );
            let index = data.cells.index(cell.0 as usize, cell.1 as usize);
            let slot = calculated_slot(&mut self.strings, &value);
            if data.cells.calculated_cell_at(index) != Some(slot) {
                assert!(
                    data.cells.set_derived(index, slot.0, slot.1),
                    "calculated overlay allocation failed"
                );
                changed.push(cell);
            }
        }

        self.mark_pivot_cells_dirty(owner, changed)
    }

    /// The pivot is calculated, but its output isn't placed.
    pub(super) fn refuse_pivot_place(
        &mut self,
        owner: SheetHandle,
        pivot: &mut Pivot,
        error: FormulaError,
        attempt: Option<SpillRange>,
    ) -> bool {
        pivot.placing_error = Some(error);
        self.show_pivot_error(owner, pivot, error, attempt)
    }

    /// See [`Self::show_output_error`] for how `attempt` stays registered.
    pub(super) fn show_pivot_error(
        &mut self,
        owner: SheetHandle,
        pivot: &mut Pivot,
        error: FormulaError,
        attempt: Option<SpillRange>,
    ) -> bool {
        pivot.layout = None;
        let (changed, shown_attempt) =
            self.show_output_error(owner, pivot.saved.anchor, error, attempt);
        pivot.attempt = shown_attempt;
        changed
    }
}
