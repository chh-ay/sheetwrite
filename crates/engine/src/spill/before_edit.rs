//! The spills that an edit changed, as they were before it. An edit that may be taken
//! back pays only for the spills it touches, however many the sheet has.

use rustc_hash::FxHashMap;

use super::{OwnedRun, SpillRange, SpillState};
use crate::types::CellKey;

/// By anchor. A spill that isn't here is as it was.
#[derive(Default)]
pub(super) struct SpillsBeforeEdit(FxHashMap<CellKey, SpillBefore>);

/// Without a range, the anchor had no spill and tried none.
struct SpillBefore {
    range: Option<SpillRange>,
    is_complete: bool,
    /// The cells it owned, each run with its column.
    runs: Vec<(u32, OwnedRun)>,
}

impl SpillState {
    /// From now on, notes each spill before its first change.
    pub(crate) fn note_changes(&mut self) {
        self.before_edit = Some(Box::default());
    }

    pub(crate) fn forget_changes(&mut self) {
        self.before_edit = None;
    }

    /// All of the sheet's spills, for tests.
    #[cfg(test)]
    pub(crate) fn described(&self) -> Vec<String> {
        let Self {
            ranges,
            incomplete,
            owners,
            blockers,
            before_edit,
        } = self;

        let mut lines: Vec<_> = ranges
            .iter()
            .map(|(anchor, range)| {
                let is_complete = !incomplete.contains_key(anchor);
                format!("spill {anchor:?}: {range:?} complete {is_complete}")
            })
            .collect();
        let columns = owners.iter().flat_map(|held| &held.columns);
        lines.extend(columns.flat_map(|column| {
            // The vacant ones are only room for the next spill.
            let live = column.runs.iter().filter(|run| run.is_live());
            live.map(|run| format!("spilled cells in column {}: {run:?}", column.column))
        }));
        lines.sort_unstable();
        lines.push(format!("spill blockers {blockers:?}"));
        lines.push(format!("spills are noted {}", before_edit.is_some()));
        lines
    }

    /// How many spills are noted, which no result shows.
    #[cfg(test)]
    pub(crate) fn noted_count(&self) -> usize {
        self.before_edit
            .as_deref()
            .map_or(0, |before| before.0.len())
    }

    /// Notes the spill of `anchor` as it is now, unless nobody asked for it or an
    /// older state is noted. Everything that changes a spill calls this first.
    #[inline]
    pub(super) fn note(&mut self, anchor: CellKey) {
        if self.before_edit.is_some() {
            self.note_once(anchor);
        }
    }

    /// Out of line, because most edits note nothing.
    #[inline(never)]
    fn note_once(&mut self, anchor: CellKey) {
        let is_noted = |before: &SpillsBeforeEdit| before.0.contains_key(&anchor);
        if self.before_edit.as_deref().is_none_or(is_noted) {
            return;
        }

        let before = self.spill_now(anchor);
        if let Some(noted) = self.before_edit.as_deref_mut() {
            noted.0.insert(anchor, before);
        }
    }

    fn spill_now(&self, anchor: CellKey) -> SpillBefore {
        let range = self.attempt(anchor);
        let runs = self.owners.iter().zip(range).flat_map(|(owners, tried)| {
            let nearby = owners.runs_over(tried.rect());
            nearby.filter(|(_, run)| run.anchor == anchor)
        });

        SpillBefore {
            range,
            is_complete: !self.incomplete.contains_key(&anchor),
            runs: runs.collect(),
        }
    }

    /// The spills are as they were at [`Self::note_changes`]. The cells get their
    /// results from their own notes.
    pub(crate) fn restore_changes(&mut self) {
        let Some(noted) = self.before_edit.take() else {
            return;
        };

        // First all of them leave, because one can be where another one was.
        for &anchor in noted.0.keys() {
            self.leave(anchor);
        }
        for (anchor, before) in noted.0 {
            self.put_back(anchor, before);
        }
        self.release_vacant_runs();
    }

    fn leave(&mut self, anchor: CellKey) {
        if let (Some(range), Some(owners)) = (self.attempt(anchor), self.owners.as_deref_mut()) {
            for column in anchor.1..=range.col_end {
                owners.vacate(column, anchor, anchor.0, range.row_end);
            }
        }
        self.remove_attempt(anchor);
    }

    fn put_back(&mut self, anchor: CellKey, before: SpillBefore) {
        let Some(range) = before.range else {
            return;
        };

        self.ranges.insert(anchor, range);
        if !before.is_complete {
            self.incomplete.insert(anchor, range);
        }
        if before.runs.is_empty() {
            return;
        }

        let owners = self.owners.get_or_insert_with(Box::default);
        for (column, run) in before.runs {
            if owners.reserve_column_run(column) {
                owners.insert_run(column, run);
            }
        }
    }
}
