//! Reductions over ranges that grow from row to row, such as `SUM(A$1:A5)`
//! filled down. Each goes on from the shorter one before it. It adds the same
//! numbers in the same order as from the first row, so it rounds the same.

use super::clipped_range::ClippedRange;
use super::functions::ReductionFold;
use crate::convert::rem_floor;
use crate::sheet_handle::SheetHandle;

/// So many running reductions a pass keeps at once: enough for a formula with
/// a few of them, such as `SUM(A$1:A5)-SUM(B$1:B5)`. Ranges that share no first
/// cell, such as a sliding window, replace each other here at no cost.
const CAPACITY: usize = 8;

/// A reduction over the first rows of some columns.
#[derive(Clone, Copy)]
struct RunningFold {
    sheet: SheetHandle,
    /// Its rows are those that `reduced` holds.
    cells: ClippedRange,
    reduced: Reduced,
}

/// The state of a reduction, and whether every cell it read was a literal or empty.
#[derive(Clone, Copy)]
pub(super) struct Reduced {
    pub(super) fold: ReductionFold,
    pub(super) literal_only: bool,
}

#[derive(Default)]
pub(crate) struct RunningFolds {
    folds: Vec<RunningFold>,
    /// The entry that the next new reduction replaces.
    next: usize,
}

impl RunningFolds {
    /// The entry for the reduction of `fold`'s kind that starts where `cells` do.
    fn position(
        &self,
        sheet: SheetHandle,
        cells: ClippedRange,
        fold: &ReductionFold,
    ) -> Option<usize> {
        self.folds.iter().position(|kept| {
            kept.sheet == sheet
                && kept.cells.row_start == cells.row_start
                && kept.cells.col_start == cells.col_start
                && kept.cells.columns == cells.columns
                && kept.reduced.fold.is_same_kind(fold)
        })
    }

    /// How many of the first rows of `cells` are reduced already, with the state
    /// after them.
    pub(super) fn longest_within(
        &self,
        sheet: SheetHandle,
        cells: ClippedRange,
        fold: &ReductionFold,
    ) -> Option<(usize, Reduced)> {
        let kept = &self.folds[self.position(sheet, cells, fold)?];
        (kept.cells.rows <= cells.rows).then_some((kept.cells.rows, kept.reduced))
    }

    /// Keeps `reduced`, the state after all rows of `cells`, unless it has a longer
    /// one.
    pub(super) fn keep(&mut self, sheet: SheetHandle, cells: ClippedRange, reduced: Reduced) {
        let running = RunningFold {
            sheet,
            cells,
            reduced,
        };
        if let Some(place) = self.position(sheet, cells, &reduced.fold) {
            if self.folds[place].cells.rows < cells.rows {
                self.folds[place] = running;
            }
        } else if self.folds.len() < CAPACITY {
            self.folds.push(running);
        } else {
            self.folds[self.next] = running;
            self.next = rem_floor(self.next + 1, CAPACITY);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.folds.clear();
    }
}
