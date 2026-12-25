//! Pivots follow the rows and columns that move.

use sheetwrite_base::{Axis, LineShift};

use super::shown::note_pivot;
use super::{Pivot, SourceRef};
use crate::calc::carry_bounds;
use crate::sheet_handle::SheetHandle;
use crate::store::pivot_output::shift_anchor;
use crate::store::CellStore;

/// One row or column insert or delete on `sheet`, as pivots move with it.
#[derive(Clone, Copy)]
struct PivotShift {
    sheet: SheetHandle,
    shift: LineShift,
    /// The sheet's row or column count after the edit.
    extent_after: usize,
}

impl PivotShift {
    /// Moves the range source and the anchor of `pivot`, owned by sheet
    /// `owner`, and marks it pending when either moved.
    fn apply(self, owner: SheetHandle, pivot: &mut Pivot) {
        let definition = &mut pivot.saved;
        let source_moved = self.move_source(&mut definition.source);

        if owner == self.sheet {
            let coordinate = match self.shift.axis() {
                Axis::Row => &mut definition.anchor.0,
                Axis::Column => &mut definition.anchor.1,
            };
            *coordinate = shift_anchor(*coordinate, self.shift, self.extent_after);
            pivot.layout = None;
            pivot.attempt = None;
        }

        if source_moved || owner == self.sheet {
            pivot.pending.rebuild = true;
            pivot.pending.readmit = true;
        }
    }

    /// Follows the edit in a range source; whether the source is on the edited
    /// sheet.
    fn move_source(self, source: &mut SourceRef) -> bool {
        let SourceRef::Range {
            sheet,
            rows,
            columns,
        } = source
        else {
            return false;
        };
        if *sheet != self.sheet {
            return false;
        }

        let (first, last) = match self.shift.axis() {
            Axis::Row => rows,
            Axis::Column => columns,
        };
        if !carry_bounds(self.shift, first, last) {
            *source = SourceRef::Invalid;
        }

        true
    }
}

impl CellStore {
    /// Moves range sources and anchors with a row or column insert or delete
    /// on `sheet`. Core also remaps or drops field indices and sends the
    /// definitions again; this step only moves the spans and marks the moved
    /// pivots pending. The edit cleared the sheet's spills, so the moved
    /// pivots rebuild and place their output again.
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
            for (index, pivot) in pivots.iter_mut().enumerate() {
                let was_waiting = !pivot.pending.is_empty();
                let notes = registry.before_edit.as_mut();
                note_pivot(notes, (owner, index), pivot, was_waiting);
                edit.apply(owner, pivot);
            }
        }
    }
}
