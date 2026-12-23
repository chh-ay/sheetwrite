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
//! they are in a loop again, it belongs to the sheet. As in Excel, its formulas
//! that don't spill then show 0 for the rest of the pass, and its spills run
//! again with that 0. Spills that form a loop on their own show 0 themselves.
//! Each step empties a spill for the first time or settles a formula for good,
//! so there are only so many, and between two of them the waves are limited.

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
    /// The formulas that ran as spills, also when they gave one cell.
    pub(super) anchors: FormulaBits,
    /// Every formula that ran in a wave, once for each run.
    pub(super) ran: Vec<FormulaId>,
    /// Whether a formula ran twice, or before one it may read. Without either
    /// no loop changed a cell.
    pub(super) may_loop: bool,
    /// Whether the edit wrote a formula, which can close a loop that changes no
    /// cell.
    pub(super) has_new_formulas: bool,
    /// Spills in a loop that started again from empty cells.
    pub(super) restarted: FormulaBits,
    /// Formulas that show 0 for the rest of the pass, because of a loop.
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
    pub(super) fn new(seeds: &[SheetHandle], has_new_formulas: bool) -> Self {
        Self {
            seeded_sheets: seeds.iter().copied().collect(),
            has_new_formulas,
            ..Self::default()
        }
    }
}

/// A pass whose spills run in waves.
pub(super) struct WavePass<'a> {
    pub(super) affected: &'a mut FormulaWork,
    pub(super) results: &'a mut FormulaResults,
    pub(super) settle: &'a mut SpillSettle,
}

/// An anchor that a wave runs.
#[derive(Clone, Copy)]
pub(super) struct PendingAnchor {
    pub(super) id: FormulaId,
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

impl Turns<'_> {
    /// Whether the formula `id` is a spill that has yet to start.
    pub(super) fn is_to_come(&self, id: FormulaId) -> bool {
        self.spills.ids.contains(id) && !self.finished.contains(id) && !self.started.contains(id)
    }
}

impl CellStore {
    /// Runs the spills of the pass until none has to run again, and adds the
    /// formulas that their cells reach to it. Returns `false` when the
    /// dependency index went away, which ends the pass.
    pub(super) fn settle_dynamic_arrays(&mut self, pass: &mut WavePass<'_>) -> bool {
        pass.results.waves = Some(Box::default());
        let mut wave = FormulaWork::default();
        wave.extend(pass.affected.ids());
        let has_index = loop {
            let spills = self.pending_array_anchors(&wave);
            let looping = match pass.settle.swing.phase() {
                _ if spills.reach.is_empty() => {
                    self.loops_through_spills(pass.results, pass.settle)
                }
                Phase::Swinging => self.swinging_spills(&spills, pass.results, pass.settle),
                Phase::Settling | Phase::Watched => Vec::new(),
            };

            let still_waiting = if !looping.is_empty() {
                self.break_loops(looping, pass);
                let mut open = FormulaWork::default();
                open.extend(wave.ids().filter(|&id| !pass.settle.looping.contains(id)));
                open
            } else if spills.reach.is_empty() {
                break true;
            } else {
                self.run_wave(&wave, &spills, pass);
                FormulaWork::default()
            };
            let Some(next) = self.next_wave(still_waiting, pass) else {
                break false;
            };
            wave = next;
        };
        pass.results.waves = None;
        has_index
    }

    /// The formulas of `wave` that give an array with a known bound, or still
    /// hold a spill.
    pub(super) fn pending_array_anchors(&self, wave: &FormulaWork) -> PendingAnchors {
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
            let cells = match expected {
                Some(range) => spill_cells(key.sheet, range),
                None => CellRange::of_cell(key),
            };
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
    fn run_wave(&mut self, wave: &FormulaWork, spills: &PendingAnchors, pass: &mut WavePass<'_>) {
        let settle = &mut *pass.settle;
        settle.swing.waves += 1;
        settle.spill_work = 0;
        settle.swing.spills.extend(spills.ids());
        for id in spills.ids() {
            settle.anchors.insert(id);
        }
        let is_watched = matches!(settle.swing.phase(), Phase::Watched);
        let Some((index, record)) = self.graph.index().zip(pass.results.waves.as_deref_mut())
        else {
            return;
        };
        if is_watched && record.watched.is_none() {
            record.watched = Some(ChosenReads::default());
        }

        let inputs = OrderInputs {
            sheets: &self.sheets,
            slots: &self.formula_slots,
            affected: wave,
            index,
            circular: self.circular.formulas(),
        };
        let edges = SpillEdges {
            reach: &Rectangles::new(spills.reach.clone()),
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
        for id in spills.ids().filter(|&id| pass.results.is_settled(id)) {
            if let Some(key) = self.formula_slots.location(id) {
                self.empty_spill(key, settle);
            }
            turns.finished.insert(id);
        }
        for id in order.formulas {
            if spills.ids.contains(id) {
                self.run_in_turn(id, &mut turns, pass);
            } else {
                self.evaluate_one(id, pass.affected, pass.results);
            }
        }

        if is_watched {
            self.note_wanted_ranges(spills, pass);
        }
    }

    /// Runs the spill `id`, after the spills it meets that have yet to start.
    fn run_in_turn(&mut self, id: FormulaId, turns: &mut Turns<'_>, pass: &mut WavePass<'_>) {
        let mut waiting = vec![id];
        while let Some(&next) = waiting.last() {
            let key = self.formula_slots.location(next);
            let Some(anchor) =
                key.filter(|_| !turns.finished.contains(next))
                    .map(|cell| PendingAnchor {
                        id: next,
                        key: cell,
                        can_be_one_value: turns.spills.can_be_one_value.contains(next),
                    })
            else {
                waiting.pop();
                continue;
            };

            turns.started.insert(next);
            let early = match self.run_before_clearing(anchor, turns, pass) {
                EarlyRun::Meets(others) => {
                    waiting.extend(others);
                    continue;
                }
                EarlyRun::Gives(result) => Some(result),
                EarlyRun::Unsuitable => None,
            };
            self.settle_array_anchor(anchor, early, pass);
            turns.finished.insert(next);
        }
    }

    /// Keeps the range that each of `spills` wanted, and what ran in the wave.
    fn note_wanted_ranges(&self, spills: &PendingAnchors, pass: &mut WavePass<'_>) {
        let wanted = spills.reach.iter().filter_map(|&(cells, id)| {
            let anchor = (cells.row_start, cells.col_start);
            let range = self.sheets[cells.sheet].spill.attempt(anchor)?;
            Some((spill_cells(cells.sheet, range), id))
        });
        pass.settle.swing.wanted.extend(wanted);
        if let Some(record) = pass.results.waves.as_deref() {
            pass.settle.swing.ran.extend(record.runs.iter().copied());
        }
    }

    /// The formulas that have to run after the last wave: `wave`, those that
    /// read a cell before it changed, and all that used one of them. `None`
    /// without a dependency index.
    fn next_wave(&mut self, mut wave: FormulaWork, pass: &mut WavePass<'_>) -> Option<FormulaWork> {
        let index = self.graph.index()?;
        let record = pass.results.waves.as_deref_mut()?;
        let runs = std::mem::take(&mut record.runs);
        let readers = Readers::new(index, &record.chosen);

        let mut stale = readers.that_ran_early(&runs, pass);
        pass.settle.ran.extend(runs);
        while !stale.is_empty() {
            stale.retain(|&id| pass.has_to_run(id));
            wave.extend(stale.iter().copied());
            let mut cells: Vec<AbsCellKey> = stale
                .iter()
                .filter_map(|&id| self.formula_slots.location(id))
                .collect();
            stale = readers.of_cells(&mut cells);
        }
        if wave.is_empty() {
            return Some(wave);
        }

        // Written references alone can close a loop, whatever its cells hold.
        self.order_affected(&wave, pass.results, self.circular.is_iterating());
        self.flush_circular(pass.results);
        Some(wave)
    }
}

impl WavePass<'_> {
    fn has_run(&self, id: FormulaId) -> bool {
        self.affected.contains(id) && self.results.has(id)
    }

    /// Takes back the result of `id`, or adds it to the pass. `false` when it
    /// has yet to run anyway, or shows a loop for good.
    fn has_to_run(&mut self, id: FormulaId) -> bool {
        if self.affected.insert(id) {
            return true;
        }
        if !self.results.has(id) || self.settle.looping.contains(id) {
            return false;
        }

        self.results.unsettle(id);
        self.settle.may_loop = true;
        true
    }
}

pub(super) fn cells_of(area: CellRange) -> impl Iterator<Item = AbsCellKey> {
    let rows = area.row_start..=area.row_end;
    rows.flat_map(move |row| {
        let columns = area.col_start..=area.col_end;
        columns.map(move |column| AbsCellKey::from_local(area.sheet, (row, column)))
    })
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

/// Finds the formulas that read a cell, by a written reference or by one that
/// OFFSET or INDIRECT chose.
pub(super) struct Readers<'a> {
    index: &'a DepIndex,
    choosers: Rectangles<FormulaId>,
}

impl<'a> Readers<'a> {
    pub(super) fn new(index: &'a DepIndex, chosen: &ChosenReads) -> Self {
        let choices = chosen.iter().flat_map(|(&id, reads)| {
            let ranges = reads.ranges.iter();
            ranges.map(move |&range| (range, id))
        });
        Self {
            index,
            choosers: Rectangles::new(choices.collect()),
        }
    }

    /// Sorts `cells` by sheet.
    pub(super) fn of_cells(&self, cells: &mut [AbsCellKey]) -> Vec<FormulaId> {
        cells.sort_unstable_by_key(|cell| cell.sheet.raw());
        let chosen = cells
            .iter()
            .flat_map(|&cell| self.choosers.all_meeting(CellRange::of_cell(cell)));
        let mut readers: Vec<FormulaId> = chosen.collect();
        for on_sheet in cells.chunk_by(|left, right| left.sheet == right.sheet) {
            let locals: Vec<CellKey> = on_sheet.iter().map(|cell| cell.local()).collect();
            readers.extend(direct_readers(self.index, on_sheet[0].sheet, &locals));
        }
        readers
    }

    /// The formulas that ran before a cell they read changed, or before a spill
    /// asked them to run again, and those that the pass had not reached. `runs`
    /// lists the last wave.
    fn that_ran_early(&self, runs: &[FormulaId], pass: &mut WavePass<'_>) -> Vec<FormulaId> {
        let changes = std::mem::take(&mut pass.settle.changes);
        let cells = std::mem::take(&mut pass.settle.changed_cells);
        let again = std::mem::take(&mut pass.settle.again);
        let cells_of = |at: usize| {
            let next: Option<&SpillChange> = changes.get(at + 1);
            let end = next.map_or(cells.len(), |change| change.first_cell);
            &cells[changes[at].first_cell..end]
        };

        // Most readers run after the last change, or have yet to run. One search
        // for all changes shows whether it takes a closer look.
        let mut changed: Vec<AbsCellKey> = Vec::with_capacity(cells.len());
        for (at, change) in changes.iter().enumerate() {
            let on_sheet = |&cell: &CellKey| AbsCellKey::from_local(change.bounds.sheet, cell);
            changed.extend(cells_of(at).iter().map(on_sheet));
        }
        let mut stale = self.of_cells(&mut changed);
        let takes_positions = !again.is_empty() || stale.iter().any(|&id| pass.has_run(id));
        let listed = if takes_positions { runs } else { &[] };
        let ran_at: FxHashMap<FormulaId, usize> = listed.iter().copied().zip(0..).collect();
        // One not in `runs` ran in an earlier wave, or has yet to run.
        let ran_before = |id, after| ran_at.get(&id).is_none_or(|&at| at < after);
        let last = changes.last().map_or(0, |change| change.after);
        let is_early = |&id: &FormulaId| pass.has_run(id) && ran_before(id, last);
        if again.is_empty() && !stale.iter().any(is_early) {
            stale.retain(|&id| !pass.affected.contains(id));
            return stale;
        }

        stale.clear();
        for (at, change) in changes.iter().enumerate() {
            let written = direct_readers(self.index, change.bounds.sheet, cells_of(at));
            let chosen = self.choosers.all_meeting(change.bounds);
            let readers = written.into_iter().chain(chosen);
            stale.extend(readers.filter(|&id| ran_before(id, change.after)));
        }
        let asked = again
            .iter()
            .filter(|spill| ran_before(spill.id, spill.after));
        stale.extend(asked.map(|spill| spill.id));
        stale
    }
}
