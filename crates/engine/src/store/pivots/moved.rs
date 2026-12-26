use std::rc::Rc;

use super::built_from::PivotPlan;
use super::output::shift_anchor;
use super::shown::note_pivot;
use super::{Pivot, SourceRef};
use crate::calc::carry_bounds;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use sheetwrite_base::{Axis, LineShift};

#[derive(Clone, Copy)]
struct PivotShift {
    sheet: SheetHandle,
    shift: LineShift,
    /// The sheet's row or column count after the edit.
    extent_after: usize,
}

impl PivotShift {
    fn apply(self, owner: SheetHandle, pivot: &mut Pivot) {
        let saved = &mut pivot.saved;
        // The document moves its own; its new plan and place come before the next calculation.
        let source_moved = !saved.is_of_document && self.move_source(&mut pivot.calculation.plan);

        if owner == self.sheet && !saved.is_of_document {
            let coordinate = match self.shift.axis() {
                Axis::Row => &mut saved.anchor.0,
                Axis::Column => &mut saved.anchor.1,
            };
            *coordinate = shift_anchor(*coordinate, self.shift, self.extent_after);
        }
        if owner == self.sheet {
            pivot.layout = None;
            pivot.attempt = None;
        }

        if source_moved || owner == self.sheet {
            pivot.calculation.pending.rebuild = true;
            pivot.readmit = true;
        }
    }

    /// Returns whether the source is on the edited sheet.
    fn move_source(self, plan: &mut Rc<PivotPlan>) -> bool {
        let SourceRef::Range {
            sheet,
            mut rows,
            mut columns,
        } = plan.source
        else {
            return false;
        };
        if sheet != self.sheet {
            return false;
        }

        let (first, last) = match self.shift.axis() {
            Axis::Row => (&mut rows.0, &mut rows.1),
            Axis::Column => (&mut columns.0, &mut columns.1),
        };
        let is_left = carry_bounds(self.shift, first, last);
        Rc::make_mut(plan).source = if is_left {
            SourceRef::Range {
                sheet,
                rows,
                columns,
            }
        } else {
            SourceRef::Invalid
        };

        true
    }
}

impl CellStore {
    /// Core also remaps or drops field indices and sends the definitions again; this step only
    /// moves the spans. The edit cleared the sheet's spills, so the moved pivots rebuild and place
    /// their output again.
    pub(crate) fn shift_pivots(&mut self, sheet: SheetHandle, shift: LineShift) {
        let extent_after = match shift.axis() {
            Axis::Row => self.sheets[sheet].cells.row_count(),
            Axis::Column => self.sheets[sheet].cells.n_cols(),
        };
        let Some(registry) = self.pivots.as_deref_mut() else {
            return;
        };
        let edit = PivotShift {
            sheet,
            shift,
            extent_after,
        };

        for (&owner, pivots) in &mut registry.sheets {
            for pivot in pivots {
                let was_waiting = pivot.is_waiting();
                let notes = registry.before_edit.as_mut();
                note_pivot(notes, owner, pivot, was_waiting);
                edit.apply(owner, pivot);
            }
        }
    }
}
