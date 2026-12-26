//! Which source rows a calculation has changed, so that a pivot updates those alone.

use super::output::attempt_cut;
use super::shown::note_pivot;
use super::source::SourceRect;
use super::Pivot;
use crate::cells::values_changed;
use crate::formula_slots::{FormulaStore, FormulaWork};
use crate::graph::DirtySeeds;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

#[derive(Default)]
pub(super) struct Pending {
    pub(super) rebuild: bool,
    pub(super) headers: bool,
    /// The cache still has the old row filters.
    pub(super) refilter: bool,
    /// The rows are unsorted and possibly repeated.
    pub(super) rows: Vec<u32>,
}

impl Pending {
    pub(super) const fn is_empty(&self) -> bool {
        !self.rebuild && !self.headers && !self.refilter && self.rows.is_empty()
    }

    /// Keeps the row buffer's capacity for the next pass.
    pub(super) fn clear(&mut self) {
        self.rebuild = false;
        self.headers = false;
        self.refilter = false;
        self.rows.clear();
    }
}

/// The source rows that the last calculations of a pivot have changed. A reader that keeps a
/// calculation of the same source brings it up to date with them. Each change here takes a new
/// revision, so everything that a reader has calculated before is older.
pub(super) struct RecentRows {
    /// Everything since then is in `rows`. A revision of all values, as in `rows`.
    known_since: u64,
    /// Each row once, with its last change.
    rows: Vec<(u64, u32)>,
}

impl RecentRows {
    /// For more rows a reader calculates anew, which takes some milliseconds. Every pivot pays for
    /// the list, also one that no reader asks about.
    const COUNT_MAX: usize = 256;

    pub(super) fn from_now() -> Self {
        Self {
            known_since: values_changed(),
            rows: Vec::new(),
        }
    }

    /// Call this whenever pending work is cleared without [`Self::note`].
    pub(super) fn forget(&mut self) {
        self.rows.clear();
        self.known_since = values_changed();
    }

    pub(super) fn note(&mut self, pending: &Pending) {
        if pending.rebuild || pending.headers || pending.rows.len() > Self::COUNT_MAX {
            self.forget();
            return;
        }

        let now = values_changed();
        for &row in &pending.rows {
            match self.rows.iter_mut().find(|(_, known)| *known == row) {
                Some((changed_at, _)) => *changed_at = now,
                None => self.rows.push((now, row)),
            }
        }
        if self.rows.len() > Self::COUNT_MAX {
            self.forget();
        }
    }

    /// Later changes of the source aren't in here yet.
    pub(super) fn known_until(&self) -> u64 {
        let noted = self.rows.iter().map(|&(at, _)| at);
        noted.max().unwrap_or(0).max(self.known_since)
    }

    /// `None` when that is too long ago.
    pub(super) fn since(&self, revision: u64) -> Option<impl Iterator<Item = u32> + '_> {
        let later = self.rows.iter().filter(move |(at, _)| *at > revision);
        (revision >= self.known_since).then(|| later.map(|&(_, row)| row))
    }
}

/// This is read before the pass clears it: the sheets, whose dirty seeds name their written cells,
/// and the formula results stored in the pass, whose ids `slots` resolves.
#[derive(Clone, Copy)]
struct PassChanges<'a> {
    sheets: &'a [SheetData],
    slots: &'a FormulaStore,
    affected: Option<&'a FormulaWork>,
}

impl CellStore {
    /// Call this before a pass clears the dirty state of `sheets`. It records the source rows
    /// written or recalculated in the pass, including the formula results in `affected`, and
    /// whether a change inside the output means that it must be placed again.
    pub(crate) fn capture_pivot_changes<I>(&mut self, sheets: I, affected: Option<&FormulaWork>)
    where
        I: IntoIterator<Item = SheetHandle> + Clone,
    {
        let Some(registry) = self.pivots.as_deref_mut() else {
            return;
        };
        let finished = |sheet: SheetHandle| sheets.clone().into_iter().any(|done| done == sheet);
        let changes = PassChanges {
            sheets: &self.sheets,
            slots: &self.formula_slots,
            affected,
        };

        for (&owner, pivots) in &mut registry.sheets {
            for pivot in pivots {
                let was_waiting = pivot.is_waiting();
                capture_pivot_change(pivot, owner, changes, &finished);
                let notes = registry.before_edit.as_mut().filter(|_| pivot.is_waiting());
                note_pivot(notes, owner, pivot, was_waiting);
            }
        }
    }
}

/// The cache tracks its own source row by row; a model's other tables only rebuild. `finished`
/// tells the sheets that the pass recalculated.
fn capture_pivot_change(
    pivot: &mut Pivot,
    owner: SheetHandle,
    changes: PassChanges<'_>,
    finished: &dyn Fn(SheetHandle) -> bool,
) {
    let skip = usize::from(pivot.calculation.source.is_some());
    let related = pivot
        .calculation
        .related
        .iter()
        .flat_map(|rects| rects.iter().skip(skip));
    let mut dependency_changes = Pending::default();
    for (index, &rect) in pivot.calculation.source.iter().chain(related).enumerate() {
        let pending = if index < skip {
            &mut pivot.calculation.pending
        } else {
            &mut dependency_changes
        };
        capture_source(changes, rect, finished(rect.sheet), pending);
    }
    if !dependency_changes.is_empty() {
        pivot.calculation.pending.rebuild = true;
    }

    if let Some(attempt) = pivot.attempt.filter(|_| finished(owner)) {
        let installed = pivot.error().is_none();
        pivot.readmit |= attempt_cut(&changes.sheets[owner], attempt, installed);
    }
}

/// Takes the dirty seeds of its sheet when `capture_dirty` (the pass finished that sheet), and the
/// formula results the pass stored.
fn capture_source(
    changes: PassChanges<'_>,
    rect: SourceRect,
    capture_dirty: bool,
    pending: &mut Pending,
) {
    let PassChanges {
        sheets,
        slots,
        affected,
    } = changes;
    let Some(data) = sheets.get(rect.sheet.index()) else {
        return;
    };

    if pending.rebuild {
        return;
    }

    if capture_dirty {
        match data.formulas.dirty_seeds() {
            DirtySeeds::All => {
                pending.rebuild = true;
                return;
            }
            DirtySeeds::Cells(cells) => {
                for &cell in cells {
                    rect.touch(cell, pending);
                }
            }
            DirtySeeds::Ranges(rects) => {
                for &dirty in rects {
                    rect.touch_rect(dirty, pending);
                }
            }
        }
    }

    // Formula results stored in the pass are not dirty seeds.
    for key in affected.into_iter().flat_map(|work| work.keys(slots)) {
        if key.sheet == rect.sheet {
            rect.touch(key.local(), pending);
        }
    }

    // Rebuilding reads each row once; updating more rows than the source
    // holds would cost more.
    if pending.rows.len() > rect.rows as usize {
        pending.rows = Vec::new();
        pending.rebuild = true;
    }
}
