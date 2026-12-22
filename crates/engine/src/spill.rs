//! Dynamic-array spill ownership for one sheet.
//!
//! [`SpillState`] records attempted spill ranges, the cells each installed
//! spill owns, and host-owned blockers. Spilled values themselves live in the
//! sheet's calculated slots, so every output write and removal goes through
//! [`CellStorage`]; this module decides which cells a spill may own.

use rustc_hash::FxHashMap;

#[cfg(any(target_arch = "wasm32", test))]
use crate::calc::SHEET_COLS;
use crate::calc::SHEET_ROWS;
use crate::cells::CellStorage;
use crate::convert::usize_from_u32;
use crate::graph::{DirtyRect, SheetFormulas};
use crate::memory::{StoreMemoryStats, SPILL_BLOCKERS, SPILL_OWNERS, SPILL_RANGES};
use crate::sheet_handle::SheetHandle;
use crate::transfer::Writer;
#[cfg(any(target_arch = "wasm32", test))]
use crate::transfer::{Reader, TransferResult};
use crate::types::{CellKey, CellRange, FormulaError, KIND_EMPTY};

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

/// Whether the spills of a sheet may own `owner_cells` cells in all.
pub(crate) const fn spill_ownership_within_budget(owner_cells: usize) -> bool {
    owner_cells <= MAX_SPILL_OWNER_CELLS
}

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

    /// What `cell` held in the vacated spill, `None` when it owned no such
    /// cell or the cell held nothing.
    pub(crate) fn value_at(&self, cell: CellKey) -> Option<(u8, u64)> {
        let range = self.range.filter(|range| range.contains(cell))?;
        let value = *self.values.get(Self::offset(range, cell))?;
        (value != NOT_OWNED && value != NO_VALUE).then_some(value)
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

    pub(crate) const fn intersects(self, other: Self) -> bool {
        self.anchor.0 <= other.row_end
            && self.row_end >= other.anchor.0
            && self.anchor.1 <= other.col_end
            && self.col_end >= other.anchor.1
    }

    pub(crate) const fn on_sheet(self, sheet: SheetHandle) -> CellRange {
        CellRange::new(
            sheet,
            self.anchor.0,
            self.anchor.1,
            self.row_end,
            self.col_end,
        )
    }

    pub(crate) const fn is_anchor_only(self) -> bool {
        self.row_end == self.anchor.0 && self.col_end == self.anchor.1
    }

    const fn columns(self) -> usize {
        (self.col_end - self.anchor.1) as usize + 1
    }

    /// The cells the range covers, row by row from its anchor.
    pub(crate) fn cell_keys(self) -> impl Iterator<Item = CellKey> {
        (self.anchor.0..=self.row_end)
            .flat_map(move |row| (self.anchor.1..=self.col_end).map(move |column| (row, column)))
    }

    /// The number of cells the range covers, its anchor included.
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
    /// A vacated run over exactly those rows is taken in place; otherwise the
    /// rows are cut from whatever covered them and a new run is inserted.
    fn own(&mut self, column: u32, anchor: CellKey, row_end: u32) {
        let row_start = anchor.0;
        let run = OwnedRun {
            row_start,
            row_end,
            anchor,
        };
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
        let Some(column_runs) = self.runs(column) else {
            return &[];
        };
        let first = column_runs.partition_point(|run| run.row_end < row_start);
        let last = column_runs.partition_point(|run| run.row_start <= row_end);
        column_runs.get(first..last).unwrap_or_default()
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

/// What one anchor's last run asked for and what it holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Spill {
    /// The range its result needs. A change inside it runs the formula again.
    wanted: SpillRange,
    /// The range whose cells it owns: `wanted` once installed, nothing while
    /// something blocks it. A spill that waits for unloaded cells keeps the
    /// range it held before.
    held: Option<SpillRange>,
}

impl Spill {
    const fn blocked(wanted: SpillRange) -> Self {
        Self { wanted, held: None }
    }

    const fn installed(range: SpillRange) -> Self {
        Self {
            wanted: range,
            held: Some(range),
        }
    }

    fn any_range(self, meets: impl Fn(SpillRange) -> bool) -> bool {
        meets(self.wanted) || self.held.is_some_and(meets)
    }
}

#[derive(Default)]
pub(crate) struct SpillState {
    /// The spills by anchor, blocked ones included ([`Self::admit`]).
    spills: FxHashMap<CellKey, Spill>,
    /// The cells installed spills own ([`OwnerRuns`]). Boxed and created by
    /// the first installed spill, so a sheet without spills keeps one
    /// pointer.
    owners: Option<Box<OwnerRuns>>,
    /// Host-owned rectangles that a spill must never cover: merges, protected
    /// ranges and validation ranges.
    blockers: Vec<SpillBlocker>,
}

impl SpillState {
    /// No attempted or installed spill, so a source write has nothing to
    /// detach and can skip every spill lookup.
    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.spills.is_empty() && self.owners.is_none()
    }

    pub(crate) fn owner_count(&self) -> usize {
        self.owners.as_ref().map_or(0, |owners| owners.owned_cells)
    }

    /// The anchor of the installed spill that owns `cell`.
    #[inline]
    pub(crate) fn owner(&self, cell: CellKey) -> Option<CellKey> {
        self.owners.as_deref()?.owner(cell)
    }

    /// Whether a spill holds a cell of `range`.
    pub(crate) fn owns_any_of(&self, range: CellRange) -> bool {
        self.owners.as_deref().is_some_and(|owners| {
            owners.owns_any_of(SpillRange {
                anchor: (range.row_start, range.col_start),
                row_end: range.row_end,
                col_end: range.col_end,
            })
        })
    }

    /// The range `anchor`'s last result needs, installed or blocked.
    pub(crate) fn attempt(&self, anchor: CellKey) -> Option<SpillRange> {
        self.spills.get(&anchor).map(|spill| spill.wanted)
    }

    /// The range whose cells `anchor` holds; `None` when something blocks it.
    pub(crate) fn installed(&self, anchor: CellKey) -> Option<SpillRange> {
        self.spills.get(&anchor)?.held
    }

    pub(crate) fn anchors(&self) -> impl Iterator<Item = CellKey> + '_ {
        self.spills.keys().copied()
    }

    pub(crate) fn installed_ranges(&self) -> impl Iterator<Item = SpillRange> + '_ {
        self.spills.values().filter_map(|spill| spill.held)
    }

    /// The attempted ranges that no spill holds: a `#SPILL!` anchor's
    /// obstructed range, or a pivot's blocked output.
    pub(crate) fn blocked_ranges(&self) -> impl Iterator<Item = SpillRange> + '_ {
        self.spills
            .values()
            .filter(|spill| spill.held.is_none())
            .map(|spill| spill.wanted)
    }

    /// Visits each attempted anchor whose range contains any of `cells`, once.
    /// A changed cell inside a spill range invalidates that anchor, so the scan
    /// stops as soon as every range has been hit.
    pub(crate) fn for_each_anchor_covering<'a>(
        &self,
        cells: impl IntoIterator<Item = &'a CellKey>,
        mut visit: impl FnMut(CellKey),
    ) {
        if self.spills.is_empty() {
            return;
        }

        let mut hit = vec![false; self.spills.len()];
        let mut unhit_spills = hit.len();

        for &cell in cells {
            for (spill_index, spill) in self.spills.values().enumerate() {
                let newly_hit = !hit[spill_index] && spill.any_range(|range| range.contains(cell));
                hit[spill_index] |= newly_hit;
                unhit_spills -= usize::from(newly_hit);
            }

            if unhit_spills == 0 {
                break;
            }
        }

        for (spill_index, &anchor) in self.spills.keys().enumerate() {
            if hit[spill_index] {
                visit(anchor);
            }
        }
    }

    pub(crate) fn for_each_anchor_intersecting(
        &self,
        rects: &[DirtyRect],
        mut visit: impl FnMut(CellKey),
    ) {
        for (&anchor, spill) in &self.spills {
            let meets_rects = |range: SpillRange| {
                let covered = DirtyRect {
                    row_start: anchor.0,
                    col_start: anchor.1,
                    row_end: range.row_end,
                    col_end: range.col_end,
                };
                rects.iter().any(|rect| rect.intersects(covered))
            };
            if spill.any_range(meets_rects) {
                visit(anchor);
            }
        }
    }

    /// Detaching a rectangle in one pass keeps bulk writes independent of
    /// installed-spill count per destination cell.
    pub(crate) fn detach_rect(&mut self, rect: DirtyRect, cells: &mut CellStorage) -> Vec<CellKey> {
        let mut dirty = Vec::new();
        self.for_each_anchor_intersecting(&[rect], |anchor| dirty.push(anchor));

        // Every owned cell lies inside its anchor's attempted range, so no
        // matching attempt means no run has a cell in `rect` to detach.
        if dirty.is_empty() {
            return dirty;
        }

        let anchors_inside: Vec<_> = dirty
            .iter()
            .copied()
            .filter(|&anchor| rect.contains(anchor))
            .collect();
        for anchor in anchors_inside {
            dirty.extend(self.clear(anchor, cells));
            self.spills.remove(&anchor);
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
    pub(crate) fn anchors_colliding_with(
        &self,
        anchor: CellKey,
        vacated: SpillRange,
    ) -> Vec<CellKey> {
        self.spills
            .iter()
            .filter(|&(&other, spill)| other != anchor && spill.wanted.intersects(vacated))
            .map(|(&other, _)| other)
            .collect()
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
        let Some(range) = self
            .spills
            .get_mut(&anchor)
            .and_then(|spill| spill.held.take())
        else {
            return;
        };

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
    }

    /// Clears every spill and forgets every attempt. Returns the cleared cells.
    pub(crate) fn clear_all(&mut self, cells: &mut CellStorage) -> Vec<CellKey> {
        let anchors: Vec<CellKey> = self.anchors().collect();
        let mut changed = Vec::new();
        for anchor in anchors {
            changed.extend(self.clear(anchor, cells));
        }
        self.spills.clear();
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

        let affected: Vec<CellKey> = self
            .spills
            .iter()
            .filter(|(_, spill)| spill.any_range(|range| range.contains(cell)))
            .map(|(&anchor, _)| anchor)
            .collect();

        let mut dirty = if self.spills.contains_key(&cell) {
            let changed = self.clear(cell, cells);
            self.spills.remove(&cell);
            changed
        } else {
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
        self.spills.remove(&anchor);
        self.compact(cells);
    }

    /// Registers `range` as the attempt of its anchor, without filling it. A pivot
    /// whose anchor shows an error keeps its anchor cell registered, so the
    /// error is spill state that a write there detaches.
    pub(crate) fn register_attempt(&mut self, range: SpillRange) {
        self.spills.insert(range.anchor, Spill::blocked(range));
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
        self.spills.insert(range.anchor, Spill::blocked(range));
        let admitted = self.collision(range, cells, formulas);
        if admitted.is_err() {
            self.compact(cells);
        }
        admitted
    }

    fn collision(
        &self,
        range: SpillRange,
        cells: &CellStorage,
        formulas: &SheetFormulas,
    ) -> Result<(), FormulaError> {
        if range.row_end as usize >= cells.row_count() || range.col_end as usize >= cells.n_cols() {
            return Err(FormulaError::Spill);
        }

        if self.blockers.iter().any(|blocker| blocker.obstructs(range)) {
            return Err(FormulaError::Spill);
        }

        // Most destinations meet no installed spill; only then is each cell's
        // owner looked up.
        let owned = self
            .owners
            .as_deref()
            .is_some_and(|owners| owners.owns_any_of(range));
        let targets = (range.anchor.0..=range.row_end)
            .flat_map(|row| (range.anchor.1..=range.col_end).map(move |column| (row, column)))
            .filter(|&cell| cell != range.anchor);
        for (row, column) in targets {
            if !cells.is_loaded(row as usize, column as usize) {
                return Err(FormulaError::Loading);
            }

            let index = cells.index(row as usize, column as usize);
            if (owned && self.owner((row, column)).is_some())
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

        self.spills.insert(anchor, Spill::installed(range));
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

        self.spills.insert(anchor, Spill::installed(range));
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

    /// Keeps the cells that [`Self::vacate`] just released for a spill whose
    /// next result waits for unloaded cells: they show `value` until it is
    /// known. `wanted` is the range the result needs, when only its
    /// destination is unloaded. Returns the cells whose value changed.
    pub(crate) fn hold(
        &mut self,
        vacated: &VacatedSpill,
        wanted: Option<SpillRange>,
        cells: &mut CellStorage,
        value: (u8, u64),
    ) -> Vec<CellKey> {
        // A cell written since then blocks the spill whatever its result is.
        let is_whole = |range: &SpillRange| vacated.owned_cells() + 1 == range.cells();
        let Some(range) = vacated.range().filter(is_whole) else {
            return Vec::new();
        };
        if !self.reserve(range, cells) {
            return Vec::new();
        }
        let changed = self.reinstall(range, cells, vacated, |_| value);
        if let Some(spill) = self.spills.get_mut(&range.anchor) {
            spill.wanted = wanted.unwrap_or(range);
        }
        changed
    }

    /// Releases run storage after spills shrink, and empty calculated chunks.
    pub(crate) fn compact(&mut self, cells: &mut CellStorage) {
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
        cells.compact_calculated();
    }

    pub(crate) fn add_memory_stats(&self, stats: &mut StoreMemoryStats) {
        stats
            .owner_mut(SPILL_RANGES)
            .add_hash_table::<CellKey, Spill>(self.spills.len(), self.spills.capacity());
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
        out.usize(self.spills.len());
        for (&(row, column), spill) in &self.spills {
            out.u32(row);
            out.u32(column);
            out.u32(spill.wanted.row_end);
            out.u32(spill.wanted.col_end);
            let held = spill.held.map(|range| (range.row_end, range.col_end));
            out.u32(u32::from(held.is_some()));
            let (row_end, col_end) = held.unwrap_or_default();
            out.u32(row_end);
            out.u32(col_end);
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

    #[cfg(any(target_arch = "wasm32", test))]
    pub(crate) fn read_transfer(input: &mut Reader<'_>) -> TransferResult<Self> {
        let mut state = Self::default();

        for _ in 0..input.count()? {
            let anchor = (input.u32()?, input.u32()?);
            let wanted = SpillRange {
                anchor,
                row_end: input.u32()?,
                col_end: input.u32()?,
            };
            let is_held = input.u32()? != 0;
            let held = SpillRange {
                anchor,
                row_end: input.u32()?,
                col_end: input.u32()?,
            };
            let held = is_held.then_some(held);
            state.spills.insert(anchor, Spill { wanted, held });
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
    use crate::store::CellStore;
    use crate::tests::support::evaluations;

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
