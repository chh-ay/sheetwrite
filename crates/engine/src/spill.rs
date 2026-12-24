//! Dynamic-array spill ownership for one sheet.
//!
//! [`SpillState`] records attempted spill ranges, the cells each installed
//! spill owns, and host-owned blockers. Spilled values themselves live in the
//! sheet's calculated slots, so every output write and removal goes through
//! [`CellStorage`]; this module decides which cells a spill may own.

mod before_edit;

use before_edit::SpillsBeforeEdit;
use rustc_hash::FxHashMap;

use crate::calc::SHEET_COLS;
use crate::calc::SHEET_ROWS;
use crate::cells::CellStorage;
use crate::convert::usize_from_u32;
use crate::graph::{DirtyRect, SheetFormulas};
use crate::memory::{StoreMemoryStats, SPILL_BLOCKERS, SPILL_OWNERS, SPILL_RANGES};
use crate::transfer::Writer;
use crate::transfer::{Reader, TransferResult};
use crate::types::{CellKey, FormulaError, KIND_EMPTY};

/// Two full columns: one spill can fill a column while the store's other
/// spills still hold as much again.
pub(crate) const MAX_SPILL_OWNER_CELLS: usize = 2 * usize_from_u32(SHEET_ROWS);
const MAX_SPILL_OWNER_BYTES: usize = 128 * 1024 * 1024;
// Bytes charged per owned cell: its share of the ownership metadata and its
// calculated value.
const SPILL_OWNER_ENTRY_BYTES: usize = 64;
// The cell limit keeps the bytes under their budget, so only cells are
// counted at run time.
const _: () = assert!(
    MAX_SPILL_OWNER_CELLS * SPILL_OWNER_ENTRY_BYTES <= MAX_SPILL_OWNER_BYTES,
    "the spill cell limit keeps owned cells within their byte budget"
);

/// What [`SpillState::vacate`] removed: the range a spill held and the value
/// each cell it owned held. The recalculation pass keeps one and reuses its
/// buffer for every anchor.
#[derive(Default)]
pub(crate) struct VacatedSpill {
    range: Option<SpillRange>,
    /// Row-major over `range`: a kept value, [`NOT_OWNED`] or [`NO_VALUE`].
    values: Vec<(u8, u64)>,
    owned_cells: usize,
}

/// A cell of the vacated range that the anchor did not own. No calculated
/// value has kind `u8::MAX`, so a written value never equals it.
const NOT_OWNED: (u8, u64) = (u8::MAX, 0);
/// An owned cell that held no calculated value. Unlike [`NOT_OWNED`] it was
/// cleared, but like it, it never equals a written value.
const NO_VALUE: (u8, u64) = (u8::MAX, 1);

impl VacatedSpill {
    /// The range the last [`SpillState::vacate`] removed, `None` when the anchor
    /// had no spill installed.
    pub(crate) const fn range(&self) -> Option<SpillRange> {
        self.range
    }

    fn reset(&mut self, range: Option<SpillRange>) {
        self.range = range;
        self.owned_cells = 0;
        self.values.clear();
        if let Some(vacated) = range {
            self.values.resize(vacated.cells(), NOT_OWNED);
        }
    }

    const fn offset(range: SpillRange, cell: CellKey) -> usize {
        (cell.0 - range.anchor.0) as usize * range.columns() + (cell.1 - range.anchor.1) as usize
    }

    fn keep(&mut self, cell: CellKey, value: Option<(u8, u64)>) {
        let Some(range) = self.range else {
            return;
        };
        if let Some(slot) = self.values.get_mut(Self::offset(range, cell)) {
            *slot = value.unwrap_or(NO_VALUE);
            self.owned_cells += 1;
        }
    }

    /// The kept values of the vacated row `row_offset` rows below `anchor`,
    /// which must be the vacated anchor: empty past its last row. Cells it did
    /// not own, or that held nothing, keep a marker no written value equals.
    fn row(&self, anchor: CellKey, row_offset: usize) -> &[(u8, u64)] {
        let Some(range) = self.range.filter(|vacated| vacated.anchor == anchor) else {
            return &[];
        };
        let columns = range.columns();
        let start = row_offset * columns;
        self.values.get(start..start + columns).unwrap_or_default()
    }

    /// The number of cells the vacated spill owned, its anchor excluded.
    pub(crate) const fn owned_cells(&self) -> usize {
        self.owned_cells
    }

    /// The vacated cells outside `installed`, the range the same anchor
    /// installed in their place: they were cleared and nothing was written
    /// back. All of them when nothing was installed.
    pub(crate) fn cleared_outside(&self, installed: Option<SpillRange>) -> Vec<CellKey> {
        let Some(range) = self.range else {
            return Vec::new();
        };
        debug_assert!(
            installed.is_none_or(|new| new.anchor == range.anchor),
            "a spill is reinstalled at its own anchor"
        );
        let mut cleared = Vec::new();
        let mut push_owned = |row: u32, first_col: u32| {
            let owned = (first_col..=range.col_end)
                .map(|column| (row, column))
                .filter(|&cell| {
                    self.values
                        .get(Self::offset(range, cell))
                        .is_some_and(|&value| value != NOT_OWNED)
                });
            cleared.extend(owned);
        };
        // Both ranges start at the anchor, so the installed one covers the
        // leading rows and columns of the vacated one.
        let (kept_rows_end, kept_cols_end) = match installed {
            Some(new) => (new.row_end, new.col_end),
            None => (range.anchor.0, range.anchor.1),
        };
        for row in range.anchor.0..=range.row_end {
            let in_kept_rows = installed.is_some() && row <= kept_rows_end;
            if !in_kept_rows {
                push_owned(row, range.anchor.1);
            } else if kept_cols_end < range.col_end {
                push_owned(row, kept_cols_end + 1);
            } else {
                // The installed range covers the whole row.
            }
        }
        cleared
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SpillRange {
    pub(crate) anchor: CellKey,
    pub(crate) row_end: u32,
    pub(crate) col_end: u32,
}

impl SpillRange {
    pub(crate) fn new(anchor: CellKey, rows: usize, columns: usize) -> Option<Self> {
        if rows == 0 || columns == 0 {
            return None;
        }
        let row_end = anchor.0.checked_add(u32::try_from(rows - 1).ok()?)?;
        let col_end = anchor.1.checked_add(u32::try_from(columns - 1).ok()?)?;
        Some(Self {
            anchor,
            row_end,
            col_end,
        })
    }

    pub(crate) const fn contains(self, cell: CellKey) -> bool {
        cell.0 >= self.anchor.0
            && cell.0 <= self.row_end
            && cell.1 >= self.anchor.1
            && cell.1 <= self.col_end
    }

    pub(crate) const fn rect(self) -> DirtyRect {
        DirtyRect {
            row_start: self.anchor.0,
            col_start: self.anchor.1,
            row_end: self.row_end,
            col_end: self.col_end,
        }
    }

    pub(crate) const fn is_anchor_only(self) -> bool {
        self.row_end == self.anchor.0 && self.col_end == self.anchor.1
    }

    const fn columns(self) -> usize {
        (self.col_end - self.anchor.1) as usize + 1
    }

    /// Cells the range covers, its anchor included.
    pub(crate) const fn cells(self) -> usize {
        ((self.row_end - self.anchor.0) as usize + 1) * self.columns()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SpillBlocker {
    pub(crate) row_start: u32,
    pub(crate) col_start: u32,
    pub(crate) row_end: u32,
    pub(crate) col_end: u32,
}

impl SpillBlocker {
    /// A blocker that covers only the anchor leaves the formula's own cell free.
    fn obstructs(self, range: SpillRange) -> bool {
        let row_start = self.row_start.max(range.anchor.0);
        let col_start = self.col_start.max(range.anchor.1);
        let row_end = self.row_end.min(range.row_end);
        let col_end = self.col_end.min(range.col_end);

        row_start <= row_end
            && col_start <= col_end
            && !(row_start == range.anchor.0
                && row_end == range.anchor.0
                && col_start == range.anchor.1
                && col_end == range.anchor.1)
    }
}

/// One column's stretch of cells that one installed spill owns, or a vacated
/// stretch kept for reuse ([`OwnedRun::VACANT`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct OwnedRun {
    row_start: u32,
    row_end: u32,
    anchor: CellKey,
}

impl OwnedRun {
    /// The anchor of a run whose spill was cleared. A spill that comes back
    /// over the same rows takes the run again in place, so clearing and
    /// reinstalling a spill moves no other run.
    const VACANT: CellKey = (u32::MAX, u32::MAX);

    fn is_live(self) -> bool {
        self.anchor != Self::VACANT
    }

    const fn rows(self) -> usize {
        (self.row_end - self.row_start) as usize + 1
    }
}

#[derive(Debug)]
struct ColumnRuns {
    column: u32,
    runs: Vec<OwnedRun>,
}

/// Vacated runs a sheet may always keep; see [`OwnerRuns::drop_vacant_runs`].
const VACANT_RUN_SLACK: usize = 64;

/// The cells installed spills own, by column (sorted, only columns that hold
/// runs): runs sorted by row that never overlap. A cell belongs to the live
/// run that covers it; a cell a source write detached is cut out of its run.
/// One run per column of a spill costs far less than one map entry per cell.
#[derive(Debug, Default)]
struct OwnerRuns {
    columns: Vec<ColumnRuns>,
    /// Cells the live runs cover, anchors included.
    owned_cells: usize,
    /// Vacated runs still in `columns`.
    vacant_runs: usize,
}

impl OwnerRuns {
    /// The anchor of the live run that covers `cell`.
    fn owner(&self, cell: CellKey) -> Option<CellKey> {
        let column_runs = self.runs(cell.1)?;
        let after = column_runs.partition_point(|run| run.row_start <= cell.0);
        let run = column_runs.get(after.checked_sub(1)?)?;
        (run.is_live() && run.row_end >= cell.0).then_some(run.anchor)
    }

    /// Room for one more run in each column from `col_start` to `col_end`.
    fn reserve_runs(&mut self, col_start: u32, col_end: u32) -> bool {
        (col_start..=col_end).all(|column| self.reserve_column_run(column))
    }

    /// Room for one more run in column `column`, adding the column if needed.
    fn reserve_column_run(&mut self, column: u32) -> bool {
        match self
            .columns
            .binary_search_by_key(&column, |spill_column| spill_column.column)
        {
            Ok(at) => self
                .columns
                .get_mut(at)
                .is_some_and(|spill_column| spill_column.runs.try_reserve(1).is_ok()),
            Err(at) => {
                let mut runs = Vec::new();
                if runs.try_reserve(1).is_err() || self.columns.try_reserve(1).is_err() {
                    return false;
                }
                self.columns.insert(at, ColumnRuns { column, runs });
                true
            }
        }
    }

    /// Gives `anchor` the rows from its own row to `row_end` in column `column`.
    fn own(&mut self, column: u32, anchor: CellKey, row_end: u32) {
        let run = OwnedRun {
            row_start: anchor.0,
            row_end,
            anchor,
        };
        self.insert_run(column, run);
    }

    /// A vacated run over exactly the same rows is taken in place; otherwise the
    /// rows are cut from whatever covered them and the new run is inserted.
    fn insert_run(&mut self, column: u32, run: OwnedRun) {
        let (row_start, row_end) = (run.row_start, run.row_end);
        let Some(column_runs) = runs_mut(&mut self.columns, column) else {
            return;
        };
        let at = column_runs.partition_point(|other| other.row_start < row_start);
        if let Some(slot) = column_runs.get_mut(at) {
            if !slot.is_live() && slot.row_start == row_start && slot.row_end == row_end {
                *slot = run;
                self.vacant_runs -= 1;
                self.owned_cells += run.rows();
                return;
            }
        }

        self.cut(column, row_start, row_end);
        let Some(column_runs) = runs_mut(&mut self.columns, column) else {
            return;
        };
        let at = column_runs.partition_point(|other| other.row_start < row_start);
        column_runs.insert(at, run);
        self.owned_cells += run.rows();
    }

    /// The runs of column `column` that meet rows `row_start..=row_end`.
    fn runs_meeting(&self, column: u32, row_start: u32, row_end: u32) -> &[OwnedRun] {
        self.runs(column).map_or(&[], |column_runs| {
            runs_between(column_runs, row_start, row_end)
        })
    }

    /// The live runs that meet `rect`, each with its column.
    fn runs_over(&self, rect: DirtyRect) -> impl Iterator<Item = (u32, OwnedRun)> + '_ {
        let first = self
            .columns
            .partition_point(|spill_column| spill_column.column < rect.col_start);
        self.columns[first..]
            .iter()
            .take_while(move |spill_column| spill_column.column <= rect.col_end)
            .flat_map(move |spill_column| {
                runs_between(&spill_column.runs, rect.row_start, rect.row_end)
                    .iter()
                    .filter(|run| run.is_live())
                    .map(move |&run| (spill_column.column, run))
            })
    }

    fn owns_all_of(&self, range: SpillRange) -> bool {
        (range.anchor.1..=range.col_end).all(|column| {
            let runs = self.runs_meeting(column, range.anchor.0, range.row_end);
            matches!(runs, [run] if run.anchor == range.anchor
                && run.row_start == range.anchor.0
                && run.row_end == range.row_end)
        })
    }

    fn owns_any_of(&self, range: SpillRange) -> bool {
        (range.anchor.1..=range.col_end).any(|column| {
            self.runs_meeting(column, range.anchor.0, range.row_end)
                .iter()
                .any(|run| run.is_live())
        })
    }

    /// Marks the runs of `anchor` in column `column` that meet rows
    /// `row_start..=row_end` vacant.
    fn vacate(&mut self, column: u32, anchor: CellKey, row_start: u32, row_end: u32) {
        let Some(column_runs) = runs_mut(&mut self.columns, column) else {
            return;
        };
        let first = column_runs.partition_point(|run| run.row_end < row_start);
        for run in column_runs[first..]
            .iter_mut()
            .take_while(|run| run.row_start <= row_end)
        {
            if run.anchor == anchor {
                self.owned_cells -= run.rows();
                self.vacant_runs += 1;
                run.anchor = OwnedRun::VACANT;
            }
        }
    }

    /// Removes rows `row_start..=row_end` of column `column` from every run:
    /// live runs keep what lies outside them, vacated runs that meet them are
    /// dropped.
    fn cut(&mut self, column: u32, row_start: u32, row_end: u32) {
        let Some(column_runs) = runs_mut(&mut self.columns, column) else {
            return;
        };
        let first = column_runs.partition_point(|run| run.row_end < row_start);
        let last = column_runs.partition_point(|run| run.row_start <= row_end);
        if first >= last {
            return;
        }

        let mut kept = Vec::new();
        for run in &column_runs[first..last] {
            if !run.is_live() {
                self.vacant_runs -= 1;
                continue;
            }
            let cut_start = run.row_start.max(row_start);
            let cut_end = run.row_end.min(row_end);
            self.owned_cells -= (cut_end - cut_start) as usize + 1;
            if run.row_start < row_start {
                kept.push(OwnedRun {
                    row_end: row_start - 1,
                    ..*run
                });
            }
            if run.row_end > row_end {
                kept.push(OwnedRun {
                    row_start: row_end + 1,
                    ..*run
                });
            }
        }
        column_runs.splice(first..last, kept);
    }

    /// Drops every vacated run once there are more than `VACANT_RUN_SLACK`
    /// of them and more than the live runs.
    fn drop_vacant_runs(&mut self) {
        if self.vacant_runs > VACANT_RUN_SLACK && self.vacant_runs > self.live_runs() {
            for spill_column in &mut self.columns {
                spill_column.runs.retain(|run| run.is_live());
            }
            self.columns
                .retain(|spill_column| !spill_column.runs.is_empty());
            self.vacant_runs = 0;
        }
    }

    fn live_runs(&self) -> usize {
        self.columns
            .iter()
            .map(|spill_column| spill_column.runs.len())
            .sum::<usize>()
            - self.vacant_runs
    }

    fn runs(&self, column: u32) -> Option<&Vec<OwnedRun>> {
        let at = self
            .columns
            .binary_search_by_key(&column, |spill_column| spill_column.column)
            .ok()?;
        self.columns.get(at).map(|spill_column| &spill_column.runs)
    }
}

/// The incomplete attempts give memory back at this many slots for each one used.
const SPARSE_FACTOR: usize = 8;
const MIN_INCOMPLETE_SLOTS: usize = 16;

#[cfg(test)]
thread_local! {
    static EXAMINED_ATTEMPTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Default)]
pub(crate) struct SpillState {
    /// Attempted ranges by anchor, obstructed ones included ([`Self::admit`]).
    ranges: FxHashMap<CellKey, SpillRange>,
    /// The attempted ranges, by anchor, whose anchor does not own every cell:
    /// obstructed, vacated, or installed with a cell since lost to a source write.
    /// Any other attempt over a cell is found through `owners`.
    incomplete: FxHashMap<CellKey, SpillRange>,
    /// The cells installed spills own ([`OwnerRuns`]). Boxed and created by
    /// the first installed spill, so a sheet without spills keeps one
    /// pointer.
    owners: Option<Box<OwnerRuns>>,
    /// Host-owned rectangles that a spill must never cover: merges, protected
    /// ranges and validation ranges.
    blockers: Vec<SpillBlocker>,
    /// While an edit may be taken back.
    before_edit: Option<Box<SpillsBeforeEdit>>,
}

impl SpillState {
    /// No attempted or installed spill, so a source write has nothing to
    /// detach and can skip every spill lookup.
    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.ranges.is_empty() && self.owners.is_none()
    }

    pub(crate) fn owner_count(&self) -> usize {
        self.owners.as_ref().map_or(0, |owners| owners.owned_cells)
    }

    /// The anchor of the installed spill that owns `cell`.
    #[inline]
    pub(crate) fn owner(&self, cell: CellKey) -> Option<CellKey> {
        self.owners.as_deref()?.owner(cell)
    }

    /// The attempted range of `anchor`, installed or obstructed.
    pub(crate) fn attempt(&self, anchor: CellKey) -> Option<SpillRange> {
        self.ranges.get(&anchor).copied()
    }

    /// The range that `anchor` spills into, if installed: only an installed
    /// spill owns its anchor cell.
    pub(crate) fn installed(&self, anchor: CellKey) -> Option<SpillRange> {
        if self.owner(anchor) != Some(anchor) {
            return None;
        }
        self.attempt(anchor)
    }

    pub(crate) fn anchors(&self) -> impl Iterator<Item = CellKey> + '_ {
        self.ranges.keys().copied()
    }

    pub(crate) fn installed_ranges(&self) -> impl Iterator<Item = SpillRange> + '_ {
        self.ranges
            .values()
            .copied()
            .filter(|range| self.owner(range.anchor) == Some(range.anchor))
    }

    /// The installed spills with a cell in `rect`, once for each column they have there.
    pub(crate) fn installed_over(&self, rect: DirtyRect) -> impl Iterator<Item = SpillRange> + '_ {
        let runs = self
            .owners
            .iter()
            .flat_map(move |owners| owners.runs_over(rect));
        runs.filter_map(|(_, run)| self.installed(run.anchor))
    }

    /// The attempted ranges that no spill holds: a `#SPILL!` anchor's
    /// obstructed range, or a pivot's blocked output.
    pub(crate) fn blocked_ranges(&self) -> impl Iterator<Item = SpillRange> + '_ {
        self.incomplete_ranges()
            .filter(|range| self.owner(range.anchor) != Some(range.anchor))
    }

    /// Visits each attempted anchor whose range contains any of `cells`. A changed
    /// cell inside a spill range invalidates that anchor. A spill that owns some of
    /// them can be visited more than once.
    pub(crate) fn for_each_anchor_covering<'a>(
        &self,
        cells: impl IntoIterator<Item = &'a CellKey>,
        mut visit: impl FnMut(CellKey),
    ) {
        if self.is_empty() {
            return;
        }

        let mut unmet: Vec<SpillRange> = self.incomplete_ranges().collect();
        let mut previous_owner = None;
        for &cell in cells {
            let owner = self.owner(cell);
            if owner != previous_owner {
                owner.into_iter().for_each(&mut visit);
                previous_owner = owner;
            }

            // Each is visited at its first cell only.
            for range in unmet.extract_if(.., |range| range.contains(cell)) {
                visit(range.anchor);
            }
        }
    }

    /// Visits, for each of `rects`, every anchor whose attempted range meets it.
    pub(crate) fn for_each_anchor_intersecting(
        &self,
        rects: &[DirtyRect],
        visit: impl FnMut(CellKey),
    ) {
        rects
            .iter()
            .flat_map(|&rect| self.attempts_over(rect))
            .for_each(visit);
    }

    /// The spills over `rect` that own every cell of their range, once each. It looks
    /// at no blocked one, so many of those cost nothing. Out of line, so its callers
    /// share one copy.
    #[inline(never)]
    pub(crate) fn complete_over(&self, rect: DirtyRect) -> Vec<CellKey> {
        let mut anchors = Vec::new();
        for (column, run) in self.owners.iter().flat_map(|owners| owners.runs_over(rect)) {
            // A complete spill has one run in each of its columns, and counts in
            // the first of them inside `rect`.
            let is_counted = column == run.anchor.1.max(rect.col_start)
                && !self.incomplete.contains_key(&run.anchor);
            if is_counted {
                anchors.push(run.anchor);
            }
        }
        anchors
    }

    /// Every anchor whose attempted range meets `rect`, once. Only incomplete
    /// attempts are scanned. Out of line, so its callers share one copy.
    #[inline(never)]
    fn attempts_over(&self, rect: DirtyRect) -> Vec<CellKey> {
        let mut anchors = self.complete_over(rect);
        anchors.extend(
            self.incomplete_ranges()
                .filter(|range| range.rect().intersects(rect))
                .map(|range| range.anchor),
        );

        debug_assert!(
            self.are_all_attempts_over(rect, &anchors),
            "the owned cells and the incomplete attempts lead to every attempt over a rectangle"
        );
        anchors
    }

    fn are_all_attempts_over(&self, rect: DirtyRect, found: &[CellKey]) -> bool {
        let mut expected: Vec<CellKey> = self
            .ranges
            .values()
            .filter(|range| range.rect().intersects(rect))
            .map(|range| range.anchor)
            .collect();
        expected.sort_unstable();
        let mut sorted = found.to_vec();
        sorted.sort_unstable();
        sorted == expected
    }

    /// Every scan of the incomplete attempts goes through here, so that a test can
    /// count what an edit examines.
    fn incomplete_ranges(&self) -> impl Iterator<Item = SpillRange> + '_ {
        self.incomplete.values().copied().inspect(|_| {
            #[cfg(test)]
            EXAMINED_ATTEMPTS.with(|count| count.set(count.get() + 1));
        })
    }

    /// Records that the spill of `anchor` owns every cell of its range.
    fn mark_complete(&mut self, anchor: CellKey) {
        self.incomplete.remove(&anchor);

        // A scan also walks the free slots, which many resolved spills leave behind.
        let kept = self.incomplete.len().max(MIN_INCOMPLETE_SLOTS);
        if self.incomplete.capacity().div_euclid(SPARSE_FACTOR) > kept {
            self.incomplete.shrink_to(kept * 2);
        }
    }

    /// Records that `anchor` does not own every cell of its attempted range.
    #[inline(never)]
    fn mark_incomplete(&mut self, anchor: CellKey) {
        let Some(range) = self.attempt(anchor) else {
            return;
        };

        self.note(anchor);
        self.incomplete.insert(anchor, range);
    }

    fn remove_attempt(&mut self, anchor: CellKey) {
        self.note(anchor);
        self.ranges.remove(&anchor);
        self.mark_complete(anchor);
    }

    /// Detaching a rectangle in one pass keeps bulk writes independent of
    /// installed-spill count per destination cell.
    pub(crate) fn detach_rect(&mut self, rect: DirtyRect, cells: &mut CellStorage) -> Vec<CellKey> {
        let mut dirty = self.attempts_over(rect);
        // Every owned cell lies inside its anchor's attempted range, so no
        // matching attempt means no run has a cell in `rect` to detach.
        if dirty.is_empty() {
            return dirty;
        }

        for anchor in dirty.clone() {
            if rect.contains(anchor) {
                dirty.extend(self.clear(anchor, cells));
                self.remove_attempt(anchor);
            } else {
                self.mark_incomplete(anchor);
            }
        }
        if let Some(owners) = self.owners.as_deref_mut() {
            for column in rect.col_start..=rect.col_end {
                owners.cut(column, rect.row_start, rect.row_end);
            }
        }
        self.compact(cells);

        dirty
    }

    /// Other anchors whose attempted range intersects `vacated`, the range
    /// `anchor` just released: they may now be able to spill.
    #[inline(never)]
    pub(crate) fn anchors_colliding_with(
        &self,
        anchor: CellKey,
        vacated: SpillRange,
    ) -> Vec<CellKey> {
        let mut colliding = self.attempts_over(vacated.rect());
        colliding.retain(|&other| other != anchor);
        colliding
    }

    /// Whether a source rectangle can replace its spill cells without cutting
    /// an installed spill away from its anchor.
    pub(crate) fn admits_source_range(&self, r0: usize, c0: usize, r1: usize, c1: usize) -> bool {
        if self.owners.is_none() {
            return true;
        }

        let cells = (c0..=c1).flat_map(|column| (r0..=r1).map(move |row| (row, column)));
        cells
            .filter_map(|(row, column)| self.owner((row as u32, column as u32)))
            .all(|(owner_row, owner_col)| {
                (r0..=r1).contains(&(owner_row as usize))
                    && (c0..=c1).contains(&(owner_col as usize))
            })
    }

    #[cfg(test)]
    pub(crate) const fn has_blockers(&self) -> bool {
        !self.blockers.is_empty()
    }

    /// Replaces the host blockers, reporting whether they changed.
    pub(crate) fn set_blockers(&mut self, blockers: Vec<SpillBlocker>) -> bool {
        if self.blockers == blockers {
            return false;
        }
        self.blockers = blockers;
        true
    }

    /// Removes only cells still owned by `anchor`; a user-written obstruction
    /// that detached from the spill remains untouched. Returns the non-anchor
    /// cells whose calculated value was removed.
    #[inline(never)]
    pub(crate) fn clear(&mut self, anchor: CellKey, cells: &mut CellStorage) -> Vec<CellKey> {
        let mut changed = Vec::new();
        self.clear_each::<false>(anchor, cells, |cell, _| changed.push(cell));
        changed
    }

    /// [`Self::clear`] of the spill `anchor` has installed, keeping in
    /// `vacated` the range and the value each removed cell held, so that
    /// [`Self::reinstall`] reports only the cells whose value changes. Returns
    /// the vacated range: `None` when `anchor` had no spill installed, which
    /// also empties `vacated`.
    pub(crate) fn vacate(
        &mut self,
        anchor: CellKey,
        cells: &mut CellStorage,
        vacated: &mut VacatedSpill,
    ) -> Option<SpillRange> {
        let range = self.installed(anchor);
        vacated.reset(range);
        if range.is_some() {
            self.clear_each::<true>(anchor, cells, |cell, value| vacated.keep(cell, value));
        }
        range
    }

    /// `KEEP_VALUES` reads each value before removing it; other clears skip
    /// that lookup, which costs a hash probe per cell on paged sheets.
    fn clear_each<const KEEP_VALUES: bool>(
        &mut self,
        anchor: CellKey,
        cells: &mut CellStorage,
        mut removed: impl FnMut(CellKey, Option<(u8, u64)>),
    ) {
        if self.owner(anchor) != Some(anchor) {
            return;
        }
        let Some(range) = self.attempt(anchor) else {
            return;
        };

        self.note(anchor);
        let mut remove = |cell: CellKey| {
            if cell == anchor || !cells.contains_cell(cell.0 as usize, cell.1 as usize) {
                return;
            }
            let index = cells.index(cell.0 as usize, cell.1 as usize);
            let value = if KEEP_VALUES {
                cells.calculated_cell_at(index)
            } else {
                None
            };
            cells.remove_calculated(index);
            removed(cell, value);
        };
        match self.owners.as_deref() {
            // A one-column spill reads its own runs in row order, which is
            // also the row-major order its cells were written in.
            Some(owners) if range.anchor.1 == range.col_end => {
                let column = range.anchor.1;
                let rows = owners
                    .runs_meeting(column, range.anchor.0, range.row_end)
                    .iter()
                    .filter(|run| run.anchor == anchor)
                    .flat_map(|run| {
                        run.row_start.max(range.anchor.0)..=run.row_end.min(range.row_end)
                    });
                for row in rows {
                    remove((row, column));
                }
            }
            _ => {
                let owned = (range.anchor.0..=range.row_end)
                    .flat_map(|row| {
                        (range.anchor.1..=range.col_end).map(move |column| (row, column))
                    })
                    .filter(|&cell| self.owner(cell) == Some(anchor));
                for cell in owned {
                    remove(cell);
                }
            }
        }
        if let Some(owners) = self.owners.as_deref_mut() {
            for column in range.anchor.1..=range.col_end {
                owners.vacate(column, anchor, range.anchor.0, range.row_end);
            }
        }
        self.mark_incomplete(anchor);
    }

    /// Clears every spill and forgets every attempt. Returns the cleared cells.
    pub(crate) fn clear_all(&mut self, cells: &mut CellStorage) -> Vec<CellKey> {
        let anchors: Vec<CellKey> = self.anchors().collect();
        let mut changed = Vec::new();
        for anchor in anchors {
            self.note(anchor);
            changed.extend(self.clear(anchor, cells));
        }
        self.ranges.clear();
        self.incomplete = FxHashMap::default();
        self.compact(cells);
        changed
    }

    /// Detaches a direct source write at `cell` from any spill. Returns the
    /// cells that must recompute: output cleared from a spill anchored at
    /// `cell`, then every anchor whose attempted range includes `cell`.
    pub(crate) fn detach_source(&mut self, cell: CellKey, cells: &mut CellStorage) -> Vec<CellKey> {
        if self.is_empty() {
            return Vec::new();
        }

        let affected = self.attempts_over(DirtyRect::cell(cell));
        if affected.is_empty() {
            return affected;
        }

        let mut dirty = if self.attempt(cell).is_some() {
            let changed = self.clear(cell, cells);
            self.remove_attempt(cell);
            changed
        } else {
            if let Some(owner) = self.owner(cell) {
                self.mark_incomplete(owner);
            }
            if let Some(owners) = self.owners.as_deref_mut() {
                owners.cut(cell.1, cell.0, cell.0);
            }
            Vec::new()
        };

        self.compact(cells);
        dirty.extend(affected);
        dirty
    }

    /// Forgets the attempt of an anchor whose formula no longer spills.
    pub(crate) fn forget(&mut self, anchor: CellKey, cells: &mut CellStorage) {
        self.remove_attempt(anchor);
        self.compact(cells);
    }

    /// Registers `range` as the attempt of its anchor, without filling it. A pivot
    /// whose anchor shows an error keeps its anchor cell registered, so the
    /// error is spill state that a write there detaches.
    pub(crate) fn register_attempt(&mut self, range: SpillRange) {
        self.note(range.anchor);
        self.ranges.insert(range.anchor, range);
        self.mark_incomplete(range.anchor);
    }

    /// Registers `range` as the attempt of its anchor and checks that every
    /// destination is inside the sheet, unblocked, loaded and empty. An
    /// obstructed attempt stays registered so clearing the obstruction
    /// invalidates the anchor.
    pub(crate) fn admit(
        &mut self,
        range: SpillRange,
        cells: &mut CellStorage,
        formulas: &SheetFormulas,
    ) -> Result<(), FormulaError> {
        self.register_attempt(range);
        // Most destinations meet no installed spill; only then is each cell's
        // owner looked up.
        let admitted = self.collision(range, cells, formulas, self.owns_any_of(range));
        if admitted.is_err() {
            self.compact(cells);
        }
        admitted
    }

    /// Out of line, so its callers share one copy.
    #[inline(never)]
    pub(crate) fn owns_any_of(&self, range: SpillRange) -> bool {
        self.owners
            .as_deref()
            .is_some_and(|owners| owners.owns_any_of(range))
    }

    /// Whether only other spills can keep one out of `range`.
    pub(crate) fn is_blocked_by_spills_only(
        &self,
        range: SpillRange,
        cells: &CellStorage,
        formulas: &SheetFormulas,
    ) -> bool {
        self.collision(range, cells, formulas, false).is_ok()
    }

    /// What keeps a spill out of `range`; the cells of others only with `sees_spills`.
    /// Out of line, so its callers share one copy.
    #[inline(never)]
    fn collision(
        &self,
        range: SpillRange,
        cells: &CellStorage,
        formulas: &SheetFormulas,
        sees_spills: bool,
    ) -> Result<(), FormulaError> {
        if range.row_end as usize >= cells.row_count() || range.col_end as usize >= cells.n_cols() {
            return Err(FormulaError::Spill);
        }

        if self.blockers.iter().any(|blocker| blocker.obstructs(range)) {
            return Err(FormulaError::Spill);
        }

        let targets = (range.anchor.0..=range.row_end)
            .flat_map(|row| (range.anchor.1..=range.col_end).map(move |column| (row, column)))
            .filter(|&cell| cell != range.anchor);
        for (row, column) in targets {
            if !cells.is_loaded(row as usize, column as usize) {
                return Err(FormulaError::Loading);
            }

            let index = cells.index(row as usize, column as usize);
            if (sees_spills && self.owner((row, column)).is_some())
                || formulas.contains((row, column))
                || cells.source_kind_at(index) != KIND_EMPTY
            {
                return Err(FormulaError::Spill);
            }
        }
        Ok(())
    }

    /// Reserves run and calculated-slot room for every output of `range`.
    /// Failure leaves the attempt registered and compacts what was reserved.
    pub(crate) fn reserve(&mut self, range: SpillRange, cells: &mut CellStorage) -> bool {
        let reserved = self
            .owners
            .get_or_insert_with(Box::default)
            .reserve_runs(range.anchor.1, range.col_end)
            && cells.reserve_derived(
                range.anchor.0 as usize,
                range.anchor.1 as usize,
                range.row_end as usize,
                range.col_end as usize,
            );

        if !reserved {
            self.compact(cells);
        }

        reserved
    }

    /// Installs an admitted, reserved `range`: every cell becomes owned by the
    /// anchor, and each non-anchor cell receives `value_at(offset)`, where
    /// `offset` is its row-major position in the range. The anchor's own value
    /// is the formula result and is stored by the caller. Returns the
    /// non-anchor cells written.
    // Always inlined into the recalculation pass. Left to LLVM, `install`
    // becomes its own WASM function next to `reinstall`, and a first install
    // of 100,000 cells then ran up to 15% slower on Linux (benchmark
    // spill-sequence-admission), with the same native instruction count.
    #[inline(always)]
    pub(crate) fn install(
        &mut self,
        range: SpillRange,
        cells: &mut CellStorage,
        mut value_at: impl FnMut(usize) -> (u8, u64),
    ) -> Vec<CellKey> {
        let anchor = range.anchor;
        let columns = range.columns();
        let rows = (range.row_end - anchor.0) as usize + 1;
        let mut changed = Vec::with_capacity((rows * columns).saturating_sub(1));

        self.mark_complete(anchor);
        let owners = self.owners.get_or_insert_with(Box::default);
        for column in anchor.1..=range.col_end {
            owners.own(column, anchor, range.row_end);
        }
        for row_offset in 0..rows {
            // The anchor, first in the range, holds the formula's own result.
            let first_col = usize::from(row_offset == 0);
            for col_offset in first_col..columns {
                let cell = (anchor.0 + row_offset as u32, anchor.1 + col_offset as u32);
                let (kind, payload) = value_at(row_offset * columns + col_offset);
                let index = cells.index(cell.0 as usize, cell.1 as usize);
                cells.set_derived(index, kind, payload);
                changed.push(cell);
            }
        }

        self.compact(cells);
        changed
    }

    /// [`Self::install`] for an anchor whose previous spill [`Self::vacate`]
    /// kept in `vacated`. Returns only the non-anchor cells whose value
    /// differs from what they held in `vacated`: cells outside its range, and
    /// cells it did not own, always count as changed. A first install keeps
    /// [`Self::install`]'s loop, which compares nothing.
    pub(crate) fn reinstall(
        &mut self,
        range: SpillRange,
        cells: &mut CellStorage,
        vacated: &VacatedSpill,
        mut value_at: impl FnMut(usize) -> (u8, u64),
    ) -> Vec<CellKey> {
        let anchor = range.anchor;
        let columns = range.columns();
        let rows = (range.row_end - anchor.0) as usize + 1;
        let mut changed = Vec::new();

        self.mark_complete(anchor);
        let owners = self.owners.get_or_insert_with(Box::default);
        for column in anchor.1..=range.col_end {
            owners.own(column, anchor, range.row_end);
        }
        for row_offset in 0..rows {
            let previous = vacated.row(anchor, row_offset);
            // The anchor, first in the range, holds the formula's own result.
            let first_col = usize::from(row_offset == 0);
            for col_offset in first_col..columns {
                let cell = (anchor.0 + row_offset as u32, anchor.1 + col_offset as u32);
                let value = value_at(row_offset * columns + col_offset);
                let index = cells.index(cell.0 as usize, cell.1 as usize);
                cells.set_derived(index, value.0, value.1);
                // A calculated slot stores a value exactly as `calculated_slot`
                // made it, so it compares with the kept one without a read back.
                debug_assert_eq!(
                    cells.calculated_cell_at(index),
                    Some(value),
                    "a calculated slot reads back the value written to it"
                );
                let unchanged = previous.get(col_offset) == Some(&value);
                changed.extend((!unchanged).then_some(cell));
            }
        }

        self.compact(cells);
        changed
    }

    /// Releases run storage after spills shrink, and empty calculated chunks.
    pub(crate) fn compact(&mut self, cells: &mut CellStorage) {
        self.release_vacant_runs();
        cells.compact_calculated();
    }

    fn release_vacant_runs(&mut self) {
        if self
            .owners
            .as_ref()
            .is_some_and(|owners| owners.owned_cells == 0)
        {
            self.owners = None;
        } else if let Some(owners) = self.owners.as_deref_mut() {
            owners.drop_vacant_runs();
        } else {
            // No spill owns a cell run: nothing to release.
        }
    }

    pub(crate) fn add_memory_stats(&self, stats: &mut StoreMemoryStats) {
        let ranges = stats.owner_mut(SPILL_RANGES);
        ranges.add_hash_table::<CellKey, SpillRange>(self.ranges.len(), self.ranges.capacity());
        ranges.add_hash_table::<CellKey, SpillRange>(
            self.incomplete.len(),
            self.incomplete.capacity(),
        );
        if let Some(runs) = self.owners.as_deref() {
            let owners = stats.owner_mut(SPILL_OWNERS);
            owners.add_vec::<OwnerRuns>(1, 1);
            owners.add_vec::<ColumnRuns>(runs.columns.len(), runs.columns.capacity());
            for spill_column in &runs.columns {
                owners.add_vec::<OwnedRun>(spill_column.runs.len(), spill_column.runs.capacity());
            }
        }
        stats
            .owner_mut(SPILL_BLOCKERS)
            .add_vec::<SpillBlocker>(self.blockers.len(), self.blockers.capacity());
    }

    pub(crate) fn write_transfer(&self, out: &mut Writer) {
        out.usize(self.ranges.len());
        for (&(row, column), range) in &self.ranges {
            out.u32(row);
            out.u32(column);
            out.u32(range.anchor.0);
            out.u32(range.anchor.1);
            out.u32(range.row_end);
            out.u32(range.col_end);
        }

        let live = self
            .owners
            .iter()
            .flat_map(|owners| owners.columns.iter())
            .flat_map(|spill_column| {
                spill_column
                    .runs
                    .iter()
                    .map(move |run| (spill_column.column, run))
            })
            .filter(|(_, run)| run.is_live());
        out.usize(live.clone().count());
        for (column, run) in live {
            out.u32(column);
            out.u32(run.row_start);
            out.u32(run.row_end);
            out.u32(run.anchor.0);
            out.u32(run.anchor.1);
        }

        out.usize(self.blockers.len());
        for blocker in &self.blockers {
            out.u32(blocker.row_start);
            out.u32(blocker.col_start);
            out.u32(blocker.row_end);
            out.u32(blocker.col_end);
        }
    }

    pub(crate) fn read_transfer(input: &mut Reader<'_>) -> TransferResult<Self> {
        let mut state = Self::default();

        for _ in 0..input.count()? {
            let key = (input.u32()?, input.u32()?);
            let range = SpillRange {
                anchor: (input.u32()?, input.u32()?),
                row_end: input.u32()?,
                col_end: input.u32()?,
            };
            state.ranges.insert(key, range);
        }

        for _ in 0..input.count()? {
            let column = input.u32()?;
            let run = OwnedRun {
                row_start: input.u32()?,
                row_end: input.u32()?,
                anchor: (input.u32()?, input.u32()?),
            };
            // Columns and their runs were written in order; anything else
            // would break the binary searches.
            let owners = state.owners.get_or_insert_with(Box::default);
            let in_order = match owners.columns.last() {
                Some(last) if last.column == column => last
                    .runs
                    .last()
                    .is_none_or(|previous| previous.row_end < run.row_start),
                Some(last) => last.column < column,
                None => true,
            };
            if !in_order || run.row_end < run.row_start || !run.is_live() || column >= SHEET_COLS {
                return Err("invalid spill ownership transfer".into());
            }
            match owners.columns.last_mut() {
                Some(last) if last.column == column => last.runs.push(run),
                _ => owners.columns.push(ColumnRuns {
                    column,
                    runs: vec![run],
                }),
            }
            owners.owned_cells += run.rows();
        }

        let owners = state.owners.as_deref();
        state.incomplete = state
            .ranges
            .values()
            .copied()
            .filter(|&range| !owners.is_some_and(|runs| runs.owns_all_of(range)))
            .map(|range| (range.anchor, range))
            .collect();

        for _ in 0..input.count()? {
            state.blockers.push(SpillBlocker {
                row_start: input.u32()?,
                col_start: input.u32()?,
                row_end: input.u32()?,
                col_end: input.u32()?,
            });
        }

        Ok(state)
    }
}

/// The runs of one column that meet rows `row_start..=row_end`.
fn runs_between(runs: &[OwnedRun], row_start: u32, row_end: u32) -> &[OwnedRun] {
    let first = runs.partition_point(|run| run.row_end < row_start);
    let last = runs.partition_point(|run| run.row_start <= row_end);
    runs.get(first..last).unwrap_or_default()
}

fn runs_mut(columns: &mut [ColumnRuns], column: u32) -> Option<&mut Vec<OwnedRun>> {
    let at = columns
        .binary_search_by_key(&column, |spill_column| spill_column.column)
        .ok()?;
    columns
        .get_mut(at)
        .map(|spill_column| &mut spill_column.runs)
}

#[cfg(test)]
mod tests {
    use crate::convert::{u32_from_usize, usize_from_u32};
    use crate::sheet_handle::SheetHandle;
    use crate::store::CellStore;
    use crate::tests::support::{evaluations, shown};

    fn anchor(store: &CellStore, sheet: u32, row: usize, column: usize) -> (u32, u32) {
        (
            store.spill_anchor_row(sheet, row, column),
            store.spill_anchor_col(sheet, row, column),
        )
    }

    const NONE: (u32, u32) = (u32::MAX, u32::MAX);

    /// Each of the stacked spills owns exactly its first `height` rows.
    fn assert_stacked_heights(store: &CellStore, sheet: u32, height: u32) {
        let rows = [0u32, 5, 10, 15]
            .into_iter()
            .flat_map(|anchor_row| (anchor_row..anchor_row + 4).map(move |row| (anchor_row, row)));
        for (anchor_row, row) in rows {
            let expected = if row < anchor_row + height {
                (anchor_row, 0)
            } else {
                NONE
            };
            assert_eq!(anchor(store, sheet, row as usize, 0), expected);
        }
    }

    // Spills start in slots and hold at most 5 by 3 cells, so they never meet each
    // other, only the numbers written into them.
    const SLOT_ROWS: usize = 6;
    const SLOT_COLUMNS: usize = 3;
    const ROWS: usize = 4 * SLOT_ROWS;
    const OUTPUT_COLUMNS: usize = 3 * SLOT_COLUMNS;
    const INPUT_COLUMN: usize = OUTPUT_COLUMNS;
    const COLUMNS: usize = OUTPUT_COLUMNS + 1;
    const FORMULAS: [&str; 4] = [
        "=SEQUENCE(J1,2)",
        "=SEQUENCE(J2,3)",
        "=TRANSPOSE(J1:J3)",
        "=J3+1",
    ];

    type Cell = (usize, usize);

    #[derive(Clone, Copy)]
    enum Source {
        Blank,
        Number(f64),
        Formula(&'static str),
    }

    const fn cell_at(index: usize) -> Cell {
        (index.div_euclid(COLUMNS), index % COLUMNS)
    }

    struct Random(u32);

    impl Random {
        fn below(&mut self, limit: usize) -> usize {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            usize_from_u32(self.0 >> 8) % limit
        }

        /// A cell and what to write there. One write in three goes to `previous`.
        fn write(&mut self, previous: Cell) -> (Cell, Source) {
            let cell = if self.below(3) == 0 {
                previous
            } else {
                (self.below(ROWS), self.below(OUTPUT_COLUMNS))
            };

            match self.below(8) {
                0 | 1 => (cell, Source::Blank),
                // At most 5, as it can also land in an input cell.
                2 | 3 => (cell, Source::Number(4.0)),
                4 => {
                    let size = [1.0, 2.0, 3.0, 4.0, 5.0][self.below(5)];
                    ((self.below(3), INPUT_COLUMN), Source::Number(size))
                }
                _ => {
                    let slot = (self.below(4) * SLOT_ROWS, self.below(3) * SLOT_COLUMNS);
                    (slot, Source::Formula(FORMULAS[self.below(FORMULAS.len())]))
                }
            }
        }
    }

    fn write(store: &mut CellStore, sheet: u32, (row, column): Cell, source: Source) {
        match source {
            Source::Blank => {
                store.clear_cell(sheet, row, column, 0);
            }
            Source::Number(number) => {
                store.set_number(sheet, row, column, number, 0);
            }
            Source::Formula(formula) => {
                store.set_formula(sheet, row, column, formula, 0);
            }
        }
    }

    /// Clears every output cell but the slots: the rows between them as one
    /// rectangle each, the cells beside them one by one.
    fn clear_obstructions(store: &mut CellStore, sheet: u32, sources: &mut [Source]) {
        for first in (0..ROWS).step_by(SLOT_ROWS) {
            let last = first + SLOT_ROWS - 1;
            store.clear_range(sheet, first + 1, 0, last, OUTPUT_COLUMNS - 1, true, false);
        }

        let is_obstruction = |index: usize| {
            let (row, column) = cell_at(index);
            column < OUTPUT_COLUMNS && (row % SLOT_ROWS > 0 || column % SLOT_COLUMNS > 0)
        };
        for index in (0..sources.len()).filter(|&index| is_obstruction(index)) {
            sources[index] = Source::Blank;
            write(store, sheet, cell_at(index), Source::Blank);
        }
    }

    /// A search for the spills over `cells` finds what a scan of all spills finds.
    fn assert_finds_every_spill(store: &CellStore, sheet: u32, cells: &[(u32, u32)]) {
        let spill = &store.sheets[SheetHandle::from_raw(sheet)].spill;
        let mut found = Vec::new();
        spill.for_each_anchor_covering(cells, |anchor| found.push(anchor));
        found.sort_unstable();
        found.dedup();

        let mut scanned: Vec<_> = spill
            .ranges
            .values()
            .filter(|range| cells.iter().any(|&cell| range.contains(cell)))
            .map(|range| range.anchor)
            .collect();
        scanned.sort_unstable();
        assert_eq!(found, scanned, "spills over {cells:?}");
    }

    /// Every cell shows what a new sheet with the same `sources` shows.
    fn assert_shows_what_a_new_sheet_shows(store: &CellStore, sheet: u32, sources: &[Source]) {
        let mut fresh = CellStore::new();
        let fresh_sheet = fresh.add_sheet(COLUMNS, ROWS);
        fresh.begin_mutation();
        for (index, &source) in sources.iter().enumerate() {
            let cell = cell_at(index);
            write(&mut fresh, fresh_sheet, cell, source);
        }
        fresh.commit_sources();

        for (row, column) in (0..sources.len()).map(cell_at) {
            assert_eq!(
                shown(store, sheet, row, column),
                shown(&fresh, fresh_sheet, row, column),
                "row {row}, column {column}"
            );
        }
    }

    /// Random edits in batches, among them a cell written twice, obstructed spills
    /// and cleared rectangles. Debug builds also check, inside the engine, each
    /// search for the spills over a rectangle.
    #[test]
    fn edits_over_many_spills_find_each_spill_and_leave_the_right_values() {
        let mut random = Random(7);
        let mut store = CellStore::new();
        let sheet = store.add_sheet(COLUMNS, ROWS);
        let mut sources = vec![Source::Blank; ROWS * COLUMNS];
        let mut compared_spills = 0;
        for step in 0..400_u32 {
            store.begin_mutation();
            let mut cell = (0, 0);
            for _ in 0..=random.below(6) {
                let source;
                (cell, source) = random.write(cell);
                write(&mut store, sheet, cell, source);
                sources[cell.0 * COLUMNS + cell.1] = source;
            }
            let other = (random.below(ROWS), random.below(OUTPUT_COLUMNS));
            let cells =
                [cell, other].map(|(row, column)| (u32_from_usize(row), u32_from_usize(column)));
            assert_finds_every_spill(&store, sheet, &cells);

            if step % 4 > 0 {
                store.commit_sources();
                continue;
            }

            clear_obstructions(&mut store, sheet, &mut sources);
            store.commit_sources();
            assert_shows_what_a_new_sheet_shows(&store, sheet, &sources);
            let spills = &store.sheets[SheetHandle::from_raw(sheet)].spill;
            assert_eq!(spills.blocked_ranges().count(), 0, "step {step}");
            compared_spills += spills.installed_ranges().count();
        }
        assert!(
            compared_spills > 200,
            "only {compared_spills} spills compared"
        );
    }

    /// The attempts that `edit` and its calculation examine.
    fn examined(store: &mut CellStore, edit: impl FnOnce(&mut CellStore)) -> usize {
        super::EXAMINED_ATTEMPTS.with(|count| count.set(0));
        store.begin_mutation();
        edit(store);
        store.commit_sources();
        super::EXAMINED_ATTEMPTS.with(std::cell::Cell::get)
    }

    /// A formula that spills down, filled down a long column, shows #SPILL! in
    /// almost every cell. An edit may look at each of them twice, not once for
    /// every other one.
    #[test]
    fn an_edit_looks_at_each_blocked_spill_twice_at_most() {
        const SPILLS: usize = 40_000;
        const INPUT: usize = 2;
        let last_row = SPILLS * 2;
        let mut store = CellStore::new();
        let sheet = store.add_sheet(3, last_row);
        store.begin_page_load();
        store.set_number(sheet, 0, INPUT, 2.0, 0);
        for row in (0..last_row).step_by(2) {
            store.set_formula(sheet, row, 0, "=SEQUENCE(C$1)", 0);
            store.set_number(sheet, row + 1, 0, 9.0, 0);
        }
        store.commit_sources();
        let blocked = store.sheets[SheetHandle::from_raw(sheet)]
            .spill
            .blocked_ranges();
        assert_eq!(blocked.count(), SPILLS);

        type Edit = fn(&mut CellStore, u32);
        let edits: [(&str, Edit); 5] = [
            ("elsewhere", |own, output| {
                own.set_number(output, 5, 1, 1.0, 0);
            }),
            ("same size", |own, output| {
                own.set_number(output, 0, INPUT, 2.0, 0);
            }),
            ("all shrink", |own, output| {
                own.set_number(output, 0, INPUT, 1.0, 0);
            }),
            ("all grow", |own, output| {
                own.set_number(output, 0, INPUT, 2.0, 0);
            }),
            ("cleared", |own, output| {
                own.clear_range(output, 0, 0, SPILLS * 2 - 1, 0, true, false);
            }),
        ];
        for (name, edit) in edits {
            let count = examined(&mut store, |own| edit(own, sheet));
            assert!(count <= SPILLS * 2, "{name}: {count} attempts examined");
        }
    }

    /// Spills stacked in one column own disjoint runs. One that shrinks and
    /// grows back takes its vacated run again, and its neighbours keep theirs;
    /// one that grows into a neighbour is obstructed and owns nothing.
    #[test]
    fn stacked_spills_in_one_column_own_their_own_runs() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(5, 40);
        store.set_number(sheet, 0, 2, 3.0, 0);
        for row in 0..20 {
            store.set_number(sheet, row, 4, (row + 1) as f64, 0);
        }
        // TAKE over a bounded range has a known largest shape, so every
        // anchor can spill in the same pass.
        for anchor_row in [0, 5, 10, 15] {
            store.set_formula(sheet, anchor_row, 0, "=TAKE($E$1:$E$20,$C$1)", 0);
        }
        store.recompute(sheet);
        assert_stacked_heights(&store, sheet, 3);

        for height in [2, 3, 2, 3] {
            store.set_number(sheet, 0, 2, f64::from(height), 0);
            store.recompute(sheet);
            assert_stacked_heights(&store, sheet, height);
        }

        store.set_number(sheet, 0, 2, 7.0, 0);
        store.recompute(sheet);
        for anchor_row in [0usize, 5, 10] {
            let cell = store.get_cell(sheet, anchor_row, 0);
            assert_eq!(cell.string().as_deref(), Some("#SPILL!"));
            assert_eq!(anchor(&store, sheet, anchor_row + 1, 0), NONE);
        }
        assert_eq!(anchor(&store, sheet, 21, 0), (15, 0));
    }

    /// The written cells obstruct the spill until they are cleared.
    #[test]
    fn writes_over_part_of_a_wide_spill_detach_and_clear_restores_it() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(6, 20);
        store.set_formula(sheet, 0, 0, "=SEQUENCE(10,4)", 0);
        store.recompute(sheet);
        assert_eq!(anchor(&store, sheet, 9, 3), (0, 0));

        store.set_number(sheet, 4, 2, 1.0, 0);
        store.recompute(sheet);
        assert_eq!(
            store.get_cell(sheet, 0, 0).string().as_deref(),
            Some("#SPILL!")
        );
        for (row, column) in [(0, 1), (3, 2), (5, 2), (9, 3)] {
            assert_eq!(anchor(&store, sheet, row, column), NONE);
        }

        store.clear_cell(sheet, 4, 2, 0);
        store.recompute(sheet);
        for row in 0..10 {
            for column in 0..4 {
                assert_eq!(anchor(&store, sheet, row, column), (0, 0), "{row},{column}");
            }
        }
        assert_eq!(store.get_cell(sheet, 9, 3).num(), 40.0);
    }

    /// A spill that grows or shrinks by a row keeps the values of the rows it
    /// still covers, so only the anchor, its readers and the readers of the
    /// gained or released cell recalculate; the others keep their results.
    #[test]
    fn a_resized_spill_wakes_only_readers_of_changed_cells() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 8);
        for row in 0..6 {
            store.set_number(sheet, row, 0, (row + 1) as f64, 0);
            store.set_bool(sheet, row, 1, row < 5, 0);
            store.set_formula(sheet, row, 3, &format!("=C{}*2", row + 1), 0);
        }
        store.set_formula(sheet, 0, 2, "=FILTER(A1:A6,B1:B6)", 0);
        store.recompute(sheet);
        assert_eq!(store.get_cell(sheet, 5, 3).num(), 0.0);

        // The anchor and D1, which reads it, then D6, which reads the gained cell.
        store.set_bool(sheet, 5, 1, true, 0);
        assert_eq!(evaluations(|| store.recompute(sheet)), 3);
        assert_eq!(anchor(&store, sheet, 5, 2), (0, 2));
        assert_eq!(store.get_cell(sheet, 5, 3).num(), 12.0);
        assert_eq!(store.get_cell(sheet, 4, 3).num(), 10.0);

        store.set_bool(sheet, 5, 1, false, 0);
        assert_eq!(evaluations(|| store.recompute(sheet)), 3);
        assert_eq!(anchor(&store, sheet, 5, 2), NONE);
        assert_eq!(store.get_cell(sheet, 5, 3).num(), 0.0);
        assert_eq!(store.get_cell(sheet, 4, 3).num(), 10.0);
    }

    const ORACLE_ROWS: usize = 12;

    /// A sheet whose spills read `values` and `kept`, with readers of every
    /// spilled cell and of each whole spill.
    fn oracle_sheet(values: &[f64], kept: &[bool]) -> (CellStore, u32) {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(8, ORACLE_ROWS + 2);
        for row in 0..ORACLE_ROWS {
            store.set_number(sheet, row, 0, values[row], 0);
            store.set_bool(sheet, row, 1, kept[row], 0);
            store.set_formula(sheet, row, 3, &format!("=C{}*2", row + 1), 0);
            store.set_formula(sheet, row, 7, &format!("=F{}+1", row + 1), 0);
        }
        store.set_formula(sheet, 0, 2, "=FILTER(A1:A12,B1:B12,0)", 0);
        store.set_formula(sheet, 0, 4, "=SUM(C1#)", 0);
        store.set_formula(sheet, 0, 5, "=SORT(FILTER(A1:B12,B1:B12,0),1,-1)", 0);
        store.recompute(sheet);
        (store, sheet)
    }

    /// After each edit, an incrementally recalculated sheet shows exactly
    /// what a sheet built from the same inputs and calculated once shows: a
    /// spill reinstalled over the same, a larger or a smaller range wakes
    /// every formula whose input changed.
    #[test]
    fn incremental_spill_changes_match_a_fresh_calculation() {
        let mut values: Vec<f64> = (0..ORACLE_ROWS).map(|row| (row % 4) as f64).collect();
        let mut kept: Vec<bool> = (0..ORACLE_ROWS).map(|row| row % 3 != 0).collect();
        let (mut store, sheet) = oracle_sheet(&values, &kept);
        let mut seed = 0x2545_f491_u32;
        for step in 0..300 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let row = seed as usize % ORACLE_ROWS;
            if seed & 0x100 == 0 {
                kept[row] = !kept[row];
                store.set_bool(sheet, row, 1, kept[row], 0);
            } else {
                values[row] = f64::from((seed >> 9) % 5);
                store.set_number(sheet, row, 0, values[row], 0);
            }
            store.recompute(sheet);

            let (fresh, fresh_sheet) = oracle_sheet(&values, &kept);
            let shown =
                (0..ORACLE_ROWS + 2).flat_map(|row| (2..8).map(move |column| (row, column)));
            for (shown_row, column) in shown {
                let incremental = store.get_cell(sheet, shown_row, column);
                let expected = fresh.get_cell(fresh_sheet, shown_row, column);
                assert_eq!(
                    (incremental.kind(), incremental.num(), incremental.string()),
                    (expected.kind(), expected.num(), expected.string()),
                    "step {step}, cell {shown_row},{column}"
                );
            }
        }
    }
}
