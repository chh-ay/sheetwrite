//! What cells showed before an edit that may be taken back. Some results can't be
//! calculated again: random numbers, circular formulas and functions of the host.

use super::CellStorage;

struct ReplacedResult {
    /// The column before the row, as the cells lie.
    place: (usize, usize),
    shown: Option<(u8, u64)>,
}

/// In the places that the cells had when the noting began.
#[derive(Default)]
pub(super) struct ReplacedResults {
    noted: Vec<ReplacedResult>,
    /// Cells are about to move, so every result was noted, and later ones would be
    /// in other places.
    has_all: bool,
}

impl CellStorage {
    /// From now on, notes the result of a cell before something replaces it.
    pub(crate) fn note_replaced_results(&mut self) {
        self.replaced_results = Some(Box::default());
    }

    pub(crate) const fn notes_replaced_results(&self) -> bool {
        self.replaced_results.is_some()
    }

    /// Notes the result that a cell shows now, unless nobody asked for it. A write of
    /// a source drops a result without this, so its caller notes it first.
    #[inline]
    pub(crate) fn note_result(&mut self, index: usize) {
        if self.replaced_results.is_some() {
            self.note_shown(index);
        }
    }

    /// Out of line, because most edits note nothing.
    #[inline(never)]
    fn note_shown(&mut self, index: usize) {
        if self.has_noted_all() {
            return;
        }

        let shown = self.calculated_cell_at(index);
        let (row, column) = self.coordinates(index);
        if let Some(results) = &mut self.replaced_results {
            results.noted.push(ReplacedResult {
                place: (column, row),
                shown,
            });
        }
    }

    /// Also when nobody asked for them.
    fn has_noted_all(&self) -> bool {
        self.replaced_results
            .as_deref()
            .is_none_or(|results| results.has_all)
    }

    /// Notes the results in `places`, which are all that the sheet has.
    pub(crate) fn note_all_results(&mut self, places: impl Iterator<Item = (usize, usize)>) {
        if self.has_noted_all() {
            return;
        }

        for (row, column) in places {
            self.note_result(self.index(row, column));
        }
        if let Some(results) = &mut self.replaced_results {
            results.has_all = true;
        }
    }

    pub(crate) fn forget_replaced_results(&mut self) {
        self.replaced_results = None;
    }

    /// The cells have the sources that they had at [`Self::note_replaced_results`], and
    /// now show the same results again.
    pub(crate) fn restore_replaced_results(&mut self) {
        let mut results = *self.replaced_results.take().unwrap_or_default();
        if results.has_all {
            self.invalidate_derived();
        }
        // Only the oldest result of a cell belongs there. A later one can be of a
        // spill that covered the cell for a while, and would replace its source.
        results.noted.sort_by_key(|result| result.place);
        results.noted.dedup_by_key(|result| result.place);
        for ReplacedResult { place, shown } in results.noted {
            let (column, row) = place;
            let index = self.index(row, column);
            match shown {
                Some((kind, payload)) => {
                    let is_set = self.set_derived(index, kind, payload);
                    debug_assert!(is_set, "the cell had a result before");
                }
                None => self.remove_calculated(index),
            }
        }
    }
}
