//! Runs the formulas that spill, and those they need, in waves.
//!
//! What a spill fills is known only once it ran, so no order is right for sure
//! beforehand. A wave runs its formulas in the order that the cells held before
//! suggest. A formula that read a cell before it changed runs again in the next
//! wave, with everything that used it. The other formulas run once, after the
//! last wave.
//!
//! **Why this ends.** Take every range that a spill wanted during some waves. If
//! these ranges close no loop, a spill reads only cells of spills before it, so
//! each wave settles at least the first spill that wasn't settled, and there are
//! no more waves than spills. More waves therefore prove a loop, also when the
//! cells that close it change from wave to wave.
//!
//! A loop can be left over from an earlier state of the workbook. So its spills
//! start once more from empty cells, which no earlier state can influence. If
//! they are in a loop again, it belongs to the sheet: they show a circular
//! reference and are settled for the rest of the pass. Each spill thus takes both
//! steps at most once, and between two such steps the waves are limited.

use super::run_spill::EarlyRun;
use super::spill_loops::{Phase, Swing};
use crate::eval::dependency::{order_wave, ChosenReads, Counts, SpillEdges};
use crate::eval::rectangles::Rectangles;
use crate::eval::*;
use crate::formula_slots::FormulaBits;
use crate::sorting::{key96, sort_by_key96};
use crate::types::CellKey;

/// The state of the waves of one pass.
#[derive(Default)]
pub(super) struct SpillSettle {
    pub(super) seeded_sheets: FxHashSet<SheetHandle>,
    /// The cells that spills built in this wave.
    pub(super) spill_work: usize,
    /// The spill each anchor held before it runs again, reused by every anchor.
    pub(super) vacated_spill: VacatedSpill,
    /// The range each resized spill had before an own edit, `None` for a new one, and
    /// where each anchor's is.
    pub(super) ranges_before: Vec<Option<SpillRange>>,
    pub(super) resized: FxHashMap<AbsCellKey, usize>,
    /// The marked spills, read when a spill first wants another's cells.
    pub(super) marked: Option<FormulaBits>,
    /// What this wave changed, and the spills it asks to run again.
    pub(super) changes: Vec<SpillChange>,
    pub(super) changed_cells: Vec<CellKey>,
    pub(super) again: Vec<RunAgain>,
    /// Every formula that ran in a wave, once for each run.
    pub(super) ran: Vec<FormulaId>,
    /// Whether a formula ran twice, or before one it may read. Without either
    /// there is no loop.
    pub(super) may_loop: bool,
    /// Spills in a loop that started again from empty cells.
    pub(super) restarted: FormulaBits,
    /// Spills that show a circular reference.
    pub(super) looping: FormulaBits,
    pub(super) swing: Swing,
}

/// Cells that a spill changed, or an anchor whose value or range did.
pub(super) struct SpillChange {
    /// The first of its cells in [`SpillSettle::changed_cells`].
    pub(super) first_cell: usize,
    pub(super) bounds: CellRange,
    /// How many formulas of the wave had run by then.
    pub(super) after: usize,
}

pub(super) struct RunAgain {
    pub(super) id: FormulaId,
    pub(super) after: usize,
}

impl SpillSettle {
    pub(super) fn new(seeds: &[SheetHandle]) -> Self {
        Self {
            seeded_sheets: seeds.iter().copied().collect(),
            ..Self::default()
        }
    }
}

/// An anchor that a wave runs.
#[derive(Clone, Copy)]
pub(super) struct PendingAnchor {
    pub(super) key: AbsCellKey,
    /// Whether the result can be one value instead of an array: the formula
    /// reads a spill, or it has one from before an edit left it no array.
    pub(super) can_be_one_value: bool,
}

/// The spills of a wave.
#[derive(Default)]
pub(super) struct PendingAnchors {
    /// In cell order, with the cells each will probably fill.
    pub(super) reach: Vec<(CellRange, FormulaId)>,
    pub(super) ids: FormulaBits,
    pub(super) can_be_one_value: FormulaBits,
}

impl PendingAnchors {
    pub(super) fn ids(&self) -> impl Iterator<Item = FormulaId> + '_ {
        self.reach.iter().map(|&(_, id)| id)
    }
}

/// Which spills of a wave ran.
pub(super) struct Turns<'a> {
    pub(super) spills: &'a PendingAnchors,
    pub(super) finished: FormulaBits,
    pub(super) started: FormulaBits,
}

impl CellStore {
    /// Runs the spills of `affected` until none has to run again, and adds the
    /// formulas that their cells reach to `affected`. Returns `false` when the
    /// dependency index went away, which ends the pass.
    pub(super) fn settle_dynamic_arrays(
        &mut self,
        affected: &mut FormulaWork,
        memo: &mut FormulaResults,
        settle: &mut SpillSettle,
    ) -> bool {
        memo.waves = Some(Box::default());
        let mut wave = FormulaWork::default();
        wave.extend(affected.ids());
        let has_index = loop {
            let spills = self.pending_array_anchors(&wave);
            let looping = match settle.swing.phase() {
                _ if spills.reach.is_empty() => self.loops_through_spills(memo, settle),
                Phase::Swinging => self.swinging_spills(&spills, memo, settle),
                Phase::Settling | Phase::Watched => Vec::new(),
            };

            let still_waiting = if !looping.is_empty() {
                self.break_loops(looping, memo, settle);
                wave
            } else if spills.reach.is_empty() {
                break true;
            } else {
                self.run_wave(&wave, &spills, affected, memo, settle);
                FormulaWork::default()
            };
            let Some(next) = self.next_wave(still_waiting, affected, memo, settle) else {
                break false;
            };
            wave = next;
        };
        memo.waves = None;
        has_index
    }

    /// The formulas of `wave` that give an array with a known bound, or still
    /// hold a spill.
    fn pending_array_anchors(&self, wave: &FormulaWork) -> PendingAnchors {
        let mut spills = PendingAnchors::default();
        for id in wave.ids() {
            let Some((entry, key)) = self
                .formula_slots
                .get(id)
                .zip(self.formula_slots.location(id))
            else {
                continue;
            };
            let array = entry.ast.as_ref().filter(|_| entry.produces_array());
            let bound = array.and_then(|ast| self.spill_bound(ast, key.sheet));

            // An edit of the cells it reads can leave a formula no array; its
            // old spill has to go.
            let held = self.sheets[key.sheet].spill.attempt(key.local());
            if bound.is_none() && held.is_none() {
                continue;
            }

            let expected = held.or_else(|| {
                let extent = bound?.largest()?;
                SpillRange::new(key.local(), extent.rows, extent.columns)
            });
            let cells = expected.map_or(CellRange::of_cell(key), |range| {
                spill_cells(key.sheet, range)
            });
            spills.reach.push((cells, id));
            spills.ids.insert(id);
            if entry.has_spill_refs() || bound.is_none() {
                spills.can_be_one_value.insert(id);
            }
        }
        sort_by_key96(&mut spills.reach, |(cells, _)| {
            key96(cells.sheet.raw(), cells.row_start, cells.col_start)
        });
        spills
    }

    /// Runs `spills` and the formulas of `wave` that they need.
    fn run_wave(
        &mut self,
        wave: &FormulaWork,
        spills: &PendingAnchors,
        affected: &mut FormulaWork,
        memo: &mut FormulaResults,
        settle: &mut SpillSettle,
    ) {
        settle.swing.waves += 1;
        settle.spill_work = 0;
        settle.swing.spills.extend(spills.ids());
        let is_watched = matches!(settle.swing.phase(), Phase::Watched);
        let (Some(index), Some(record)) = (self.graph.index(), memo.waves.as_deref_mut()) else {
            return;
        };
        if is_watched && record.watched.is_none() {
            record.watched = Some(ChosenReads::default());
        }

        let reach = Rectangles::new(spills.reach.clone());
        let inputs = OrderInputs {
            sheets: &self.sheets,
            slots: &self.formula_slots,
            affected: wave,
            index,
            circular: self.circular.formulas(),
        };
        let edges = SpillEdges {
            reach: &reach,
            chosen: &record.chosen,
            counts: Counts::Possible,
        };
        let order = order_wave(inputs, wave, spills.ids(), edges);
        settle.may_loop |= order.skipped_an_edge;
        let mut turns = Turns {
            spills,
            finished: FormulaBits::default(),
            started: FormulaBits::default(),
        };
        // Those on or behind a loop of written references have their result.
        for id in spills.ids().filter(|&id| memo.is_settled(id)) {
            if let Some(key) = self.formula_slots.location(id) {
                self.empty_spill(key, settle);
            }
            turns.finished.insert(id);
        }

        let mut waiting = Vec::new();
        for id in order.formulas {
            if !spills.ids.contains(id) {
                self.evaluate_one(id, affected, memo);
                continue;
            }
            waiting.push(id);
            while let Some(&id) = waiting.last() {
                let key = self.formula_slots.location(id);
                let Some(key) = key.filter(|_| !turns.finished.contains(id)) else {
                    waiting.pop();
                    continue;
                };
                let anchor = PendingAnchor {
                    key,
                    can_be_one_value: spills.can_be_one_value.contains(id),
                };
                turns.started.insert(id);
                let early = self.run_before_clearing(id, anchor, &turns, affected, memo, settle);
                let result = match early {
                    EarlyRun::Meets(others) => {
                        waiting.extend(others);
                        continue;
                    }
                    EarlyRun::Gives(result) => Some(result),
                    EarlyRun::Unsuitable => None,
                };
                self.settle_array_anchor(id, anchor, result, affected, memo, settle);
                turns.finished.insert(id);
            }
        }
        if is_watched {
            let wanted = spills.reach.iter().filter_map(|&(cells, id)| {
                let anchor = (cells.row_start, cells.col_start);
                let range = self.sheets[cells.sheet].spill.attempt(anchor)?;
                Some((spill_cells(cells.sheet, range), id))
            });
            settle.swing.wanted.extend(wanted);
        }
        if let Some(record) = memo.waves.as_deref().filter(|_| is_watched) {
            settle.swing.ran.extend(record.runs.iter().copied());
        }
    }

    /// The formulas that have to run after the last wave: `wave`, those that
    /// read a cell before it changed, and all that used one of them. `None`
    /// without a dependency index.
    fn next_wave(
        &mut self,
        mut wave: FormulaWork,
        affected: &mut FormulaWork,
        memo: &mut FormulaResults,
        settle: &mut SpillSettle,
    ) -> Option<FormulaWork> {
        let index = self.graph.index()?;
        let record = memo.waves.as_deref_mut()?;
        let runs = std::mem::take(&mut record.runs);
        let choices = record.chosen.iter();
        let choices = choices.flat_map(|(&id, reads)| reads.ranges.iter().map(move |&it| (it, id)));
        let choosers = Rectangles::new(choices.collect());
        let has_run = |id| affected.contains(id) && memo.has(id);
        let is_due = |id| affected.contains(id) && !memo.has(id);
        let mut stale = Vec::new();
        settle.take_early_runs(index, &runs, &choosers, has_run, is_due, &mut stale);
        settle.ran.extend(runs);

        let mut cells: Vec<AbsCellKey> = Vec::new();
        while !stale.is_empty() {
            cells.clear();
            for id in stale.drain(..) {
                if !affected.insert(id) {
                    if !memo.has(id) || settle.looping.contains(id) {
                        continue;
                    }
                    memo.unsettle(id);
                    settle.may_loop = true;
                }
                wave.insert(id);
                cells.extend(self.formula_slots.location(id));
            }
            stale.extend(readers_of(index, &mut cells));
            stale.extend(
                cells
                    .iter()
                    .flat_map(|&cell| choosers.all_meeting(CellRange::of_cell(cell))),
            );
        }
        if wave.is_empty() {
            return Some(wave);
        }

        // Written references alone can close a loop, whatever its cells hold.
        self.order_affected(&wave, memo, self.circular.is_iterating());
        self.flush_circular(memo);
        Some(wave)
    }
}

pub(super) const fn spill_cells(sheet: SheetHandle, range: SpillRange) -> CellRange {
    let rect = range.rect();
    CellRange::new(
        sheet,
        rect.row_start,
        rect.col_start,
        rect.row_end,
        rect.col_end,
    )
}

/// The formulas that read one of `cells` by a written reference. Sorts them.
fn readers_of(index: &DepIndex, cells: &mut [AbsCellKey]) -> Vec<FormulaId> {
    cells.sort_unstable_by_key(|cell| cell.sheet.raw());
    let of_one_sheet = cells.chunk_by(|left, right| left.sheet == right.sheet);
    of_one_sheet
        .flat_map(|cells| {
            let locals: Vec<CellKey> = cells.iter().map(|cell| cell.local()).collect();
            direct_readers(index, cells[0].sheet, &locals)
        })
        .collect()
}

impl SpillSettle {
    /// Adds to `stale` the formulas that ran before a cell they read changed, or
    /// before a spill asked them to run again, and those that no edit had
    /// reached. `has_run` tells a formula with a result, and `is_due` one that
    /// still runs in this pass.
    fn take_early_runs(
        &mut self,
        index: &DepIndex,
        runs: &[FormulaId],
        choosers: &Rectangles<FormulaId>,
        has_run: impl Fn(FormulaId) -> bool,
        is_due: impl Fn(FormulaId) -> bool,
        stale: &mut Vec<FormulaId>,
    ) {
        let changes = std::mem::take(&mut self.changes);
        let cells = std::mem::take(&mut self.changed_cells);
        let again = std::mem::take(&mut self.again);

        // Most readers run after the last change, or haven't run yet. One search
        // for all changes shows whether it takes a closer look.
        let cells_of = |at: usize| {
            let end = changes
                .get(at + 1)
                .map_or(cells.len(), |next| next.first_cell);
            &cells[changes[at].first_cell..end]
        };
        let mut all: Vec<AbsCellKey> = Vec::with_capacity(cells.len());
        for (at, change) in changes.iter().enumerate() {
            let sheet = change.bounds.sheet;
            all.extend(
                cells_of(at)
                    .iter()
                    .map(|&cell| AbsCellKey::from_local(sheet, cell)),
            );
        }
        let mut readers = readers_of(index, &mut all);
        for change in &changes {
            readers.extend(choosers.all_meeting(change.bounds));
        }
        let is_read = readers.iter().any(|&id| has_run(id));
        let ran_at: FxHashMap<FormulaId, usize> = if is_read || !again.is_empty() {
            runs.iter().copied().zip(0..).collect()
        } else {
            FxHashMap::default()
        };
        // One not in `runs` ran in an earlier wave, or has not run yet.
        let ran_before = |id, after| ran_at.get(&id).is_none_or(|&at| at < after);
        let last = changes.last().map_or(0, |change| change.after);
        if again.is_empty()
            && !readers
                .iter()
                .any(|&id| has_run(id) && ran_before(id, last))
        {
            stale.extend(
                readers
                    .into_iter()
                    .filter(|&id| !has_run(id) && !is_due(id)),
            );
            return;
        }

        let asked = again
            .iter()
            .filter(|spill| ran_before(spill.id, spill.after));
        stale.extend(asked.map(|spill| spill.id));
        for (at, change) in changes.iter().enumerate() {
            let written = direct_readers(index, change.bounds.sheet, cells_of(at));
            let readers = written
                .into_iter()
                .chain(choosers.all_meeting(change.bounds));
            stale.extend(readers.filter(|&id| ran_before(id, change.after)));
        }
    }
}
