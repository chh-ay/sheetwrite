//! What cells showed before an edit that may be taken back. Some results can't be
//! calculated again: random numbers, circular formulas and functions of the host.

use super::CellStorage;

pub(super) struct ReplacedResult {
    index: usize,
    shown: Option<(u8, u64)>,
}

impl CellStorage {
    /// From now on, notes the result of a cell before something replaces it.
    pub(crate) fn note_replaced_results(&mut self) {
        self.replaced_results = Some(Vec::new());
    }

    /// Notes the result that a cell shows now, unless nobody asked for it. A write of
    /// a source drops a result without this, so its caller notes it first.
    #[inline]
    pub(crate) fn note_result(&mut self, index: usize) {
        if self.replaced_results.is_none() {
            return;
        }

        let shown = self.calculated_cell_at(index);
        if let Some(noted) = &mut self.replaced_results {
            noted.push(ReplacedResult { index, shown });
        }
    }

    pub(crate) fn forget_replaced_results(&mut self) {
        self.replaced_results = None;
    }

    /// The cells have the sources that they had at [`Self::note_replaced_results`], and
    /// now show the same results again.
    pub(crate) fn restore_replaced_results(&mut self) {
        let mut noted = self.replaced_results.take().unwrap_or_default();
        // Only the oldest result of a cell belongs there. A later one can be of a
        // spill that covered the cell for a while, and would replace its source.
        noted.sort_by_key(|result| result.index);
        noted.dedup_by_key(|result| result.index);
        for ReplacedResult { index, shown } in noted {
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
