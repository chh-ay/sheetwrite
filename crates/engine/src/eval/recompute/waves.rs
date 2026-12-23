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

use crate::eval::dependency::{circular_components, order_wave, ChosenReads, Counts, SpillEdges};
use crate::eval::matrix::count_cells_built;
use crate::eval::place::FormulaOriginGuard;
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
    spill_work: usize,
    /// The spill each anchor held before it runs again, reused by every anchor.
    vacated_spill: VacatedSpill,
    /// The range each resized spill had before an own edit, `None` for a new one, and
    /// where each anchor's is.
    pub(super) ranges_before: Vec<Option<SpillRange>>,
    pub(super) resized: FxHashMap<AbsCellKey, usize>,
    /// The marked spills, read when a spill first wants another's cells.
    pub(super) marked: Option<FormulaBits>,
    /// What this wave changed, and the spills it asks to run again.
    changes: Vec<SpillChange>,
    changed_cells: Vec<CellKey>,
    again: Vec<RunAgain>,
    /// Every formula that ran in a wave, once for each run.
    ran: Vec<FormulaId>,
    /// Whether a formula ran twice, or before one it may read. Without either
    /// there is no loop.
    may_loop: bool,
    /// Spills in a loop that started again from empty cells.
    restarted: FormulaBits,
    /// Spills that show a circular reference.
    looping: FormulaBits,
    swing: Swing,
}

/// Cells that a spill changed, or an anchor whose value or range did.
struct SpillChange {
    /// The first of its cells in [`SpillSettle::changed_cells`].
    first_cell: usize,
    bounds: CellRange,
    /// How many formulas of the wave had run by then.
    after: usize,
}

struct RunAgain {
    id: FormulaId,
    after: usize,
}

/// A loop that closes through the cells of a spill.
struct SpillLoop {
    formulas: Vec<FormulaId>,
    /// Those of its formulas that spill and don't show the loop yet.
    spills: Vec<FormulaId>,
}

/// The waves since the last loop was broken.
#[derive(Default)]
struct Swing {
    waves: usize,
    spills: FormulaWork,
    /// The formulas that still ran while the waves were watched, and each
    /// range that a spill wanted then.
    ran: FormulaWork,
    wanted: FxHashSet<(CellRange, FormulaId)>,
}

impl SpillSettle {
    pub(super) fn new(seeds: &[SheetHandle]) -> Self {
        Self {
            seeded_sheets: seeds.iter().copied().collect(),
            ..Self::default()
        }
    }
}

enum Phase {
    Settling,
    /// More waves than spills: what still runs is on or behind a loop.
    Watched,
    Swinging,
}

impl Swing {
    fn phase(&self) -> Phase {
        let expected = self.spills.len() + 4;
        if self.waves <= expected {
            Phase::Settling
        } else if self.waves <= 2 * expected {
            Phase::Watched
        } else {
            Phase::Swinging
        }
    }
}

/// An anchor that a wave runs.
#[derive(Clone, Copy)]
struct PendingAnchor {
    key: AbsCellKey,
    /// Whether the result can be one value instead of an array: the formula
    /// reads a spill, or it has one from before an edit left it no array.
    can_be_one_value: bool,
}

/// The spills of a wave.
#[derive(Default)]
struct PendingAnchors {
    /// In cell order, with the cells each will probably fill.
    reach: Vec<(CellRange, FormulaId)>,
    ids: FormulaBits,
    can_be_one_value: FormulaBits,
}

impl PendingAnchors {
    fn ids(&self) -> impl Iterator<Item = FormulaId> + '_ {
        self.reach.iter().map(|&(_, id)| id)
    }
}

/// Which spills of a wave ran.
struct Turns<'a> {
    spills: &'a PendingAnchors,
    finished: FormulaBits,
    started: FormulaBits,
}

/// What a spill's formula gives while its old spill is still in place.
enum EarlyRun {
    Gives(Result<EvalMatrix, FormulaError>),
    /// It read these spills, which have to run first.
    Meets(Vec<FormulaId>),
    /// Its old cells have to be cleared first.
    Unsuitable,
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
            let cells = expected.map_or(one_cell(key), |range| spill_cells(key.sheet, range));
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
                    .flat_map(|&cell| choosers.all_meeting(one_cell(cell))),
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

    /// The loops that the cells of spills close, now that no formula has to run
    /// again.
    fn loops_through_spills(
        &self,
        memo: &FormulaResults,
        settle: &mut SpillSettle,
    ) -> Vec<SpillLoop> {
        let (Some(index), Some(record)) = (self.graph.index(), memo.waves.as_deref()) else {
            return Vec::new();
        };
        if !std::mem::take(&mut settle.may_loop) {
            return Vec::new();
        }

        let held = |id| {
            let key = self.formula_slots.location(id)?;
            let range = self.sheets[key.sheet].spill.installed(key.local())?;
            Some((spill_cells(key.sheet, range), id))
        };
        let mut ran = FormulaWork::default();
        ran.extend(settle.ran.iter().copied());
        let filled: Vec<_> = ran.ids().filter_map(held).collect();
        let edges = SpillEdges {
            reach: &Rectangles::new(filled),
            chosen: &record.chosen,
            counts: Counts::Proven,
        };
        self.loops_with(index, &ran, edges, |id| {
            !settle.looping.contains(id) && held(id).is_some()
        })
    }

    /// The spills that never settle: in a loop of everything they and their
    /// readers wanted while the waves were watched.
    fn swinging_spills(
        &self,
        spills: &PendingAnchors,
        memo: &FormulaResults,
        settle: &SpillSettle,
    ) -> Vec<SpillLoop> {
        let wanted = &settle.swing.wanted;
        let record = memo.waves.as_deref();
        let mut chosen = record
            .and_then(|found| found.watched.clone())
            .unwrap_or_default();
        for &(range, id) in wanted {
            chosen.entry(id).or_default().ranges.push(range);
        }
        let edges = SpillEdges {
            reach: &Rectangles::new(wanted.iter().copied().collect()),
            chosen: &chosen,
            counts: Counts::Contended,
        };
        let is_moving = |id| !settle.looping.contains(id);
        let mut looping = self.graph.index().map_or_else(Vec::new, |index| {
            self.loops_with(index, &settle.swing.ran, edges, |id| {
                settle.swing.spills.contains(id) && is_moving(id)
            })
        });
        if looping.is_empty() {
            let alone = spills.ids().filter(|&id| is_moving(id));
            looping.extend(alone.map(|id| SpillLoop {
                formulas: vec![id],
                spills: vec![id],
            }));
        }
        looping
    }

    /// The loops among the formulas `among` that hold a spill to break.
    fn loops_with(
        &self,
        index: &DepIndex,
        among: &FormulaWork,
        edges: SpillEdges<'_>,
        is_to_break: impl Fn(FormulaId) -> bool,
    ) -> Vec<SpillLoop> {
        let cells: Vec<AbsCellKey> = among.keys(&self.formula_slots).collect();
        let slots = &self.formula_slots;
        let components = circular_components(&self.sheets, slots, index, &cells, Some(edges));
        let circular = components.iter().filter(|&(_, is_circular)| is_circular);
        circular
            .filter_map(|(members, _)| {
                let ids = members.iter().filter_map(|&cell| self.formula_id(cell));
                let formulas: Vec<FormulaId> = ids.collect();
                let to_break = formulas.iter().copied().filter(|&id| is_to_break(id));
                let spills: Vec<FormulaId> = to_break.collect();
                (!spills.is_empty()).then_some(SpillLoop { formulas, spills })
            })
            .collect()
    }

    /// Clears the spills of `loops`. A loop whose spills were all cleared before
    /// shows a circular reference from now on.
    fn break_loops(
        &mut self,
        loops: Vec<SpillLoop>,
        memo: &mut FormulaResults,
        settle: &mut SpillSettle,
    ) {
        settle.swing = Swing::default();
        if let Some(record) = memo.waves.as_deref_mut() {
            record.watched = None;
        }
        for SpillLoop { formulas, spills } in loops {
            let mut came_back = true;
            for &id in &spills {
                came_back &= !settle.restarted.insert(id);
            }
            for id in spills {
                let Some(key) = self.formula_slots.location(id) else {
                    continue;
                };
                self.empty_spill(key, settle);
                if came_back {
                    settle.looping.insert(id);
                    self.settle_result(id, Value::Error(FormulaError::Circular), memo);
                } else {
                    self.store_formula_result(id, Value::Blank);
                    settle.again.push(RunAgain { id, after: 0 });
                }
            }
            if came_back {
                self.circular.add_spill_loop(formulas);
            }
        }
    }

    /// Clears the spill of `key`, whose result is about to be another one or
    /// already is.
    fn empty_spill(&mut self, key: AbsCellKey, settle: &mut SpillSettle) {
        self.evict_spill(key, key.local(), settle);
        self.note_spill_change(key.sheet, Vec::new(), Some(key.local()), settle);
    }

    /// Runs the spill `id` if OFFSET or INDIRECT choose what it reads. No order
    /// tells beforehand which spills these are, and until it knows, nothing is
    /// cleared, so it can step back for them.
    fn run_before_clearing(
        &mut self,
        id: FormulaId,
        anchor: PendingAnchor,
        turns: &Turns<'_>,
        affected: &FormulaWork,
        memo: &mut FormulaResults,
        settle: &mut SpillSettle,
    ) -> EarlyRun {
        let entry = self.formula_slots.get(id);
        let Some(entry) = entry.filter(|it| it.reads_at_runtime() && !self.circular.is_iterating())
        else {
            return EarlyRun::Unsuitable;
        };
        let key = anchor.key;
        let held = self.sheets[key.sheet].spill.attempt(key.local());
        let own = held.map(|range| spill_cells(key.sheet, range));
        let is_own = |read: CellRange| own.is_some_and(|own| ranges_meet(read, own));
        let mut cells = entry.reads.cells.iter().map(|&cell| one_cell(cell));
        if cells.any(is_own) || entry.reads.ranges.iter().any(|&range| is_own(range)) {
            return EarlyRun::Unsuitable;
        }

        let work_before = settle.spill_work;
        let can_wait_for = |&other: &FormulaId| {
            turns.spills.ids.contains(other)
                && !turns.finished.contains(other)
                && !turns.started.contains(other)
        };
        let result = match self.evaluate_spill(id, anchor, can_wait_for, affected, memo, settle) {
            Ok(result) => result,
            Err(others) => return EarlyRun::Meets(others),
        };
        let chosen = memo
            .waves
            .as_deref()
            .and_then(|record| record.chosen.get(&id));
        if chosen.is_some_and(|reads| reads.ranges.iter().any(|&range| is_own(range))) {
            settle.spill_work = work_before;
            return EarlyRun::Unsuitable;
        }
        EarlyRun::Gives(result)
    }

    /// The result of the spill `id`, after the formulas it met without one. When
    /// `waits_for` holds for some of those, they come back instead.
    fn evaluate_spill(
        &mut self,
        id: FormulaId,
        anchor: PendingAnchor,
        waits_for: impl Fn(&FormulaId) -> bool,
        affected: &FormulaWork,
        memo: &mut FormulaResults,
        settle: &mut SpillSettle,
    ) -> Result<Result<EvalMatrix, FormulaError>, Vec<FormulaId>> {
        memo.unsettle(id);
        self.start_formula(id, memo);
        memo.unfinished.forget_host_calls();
        let work_before = settle.spill_work;
        let result = loop {
            let mut pass = EvalPass {
                affected,
                results: memo,
            };
            let result = self.run_anchor(id, anchor, &mut pass, settle);
            if memo.unfinished.is_run_complete() {
                break Ok(result);
            }

            settle.spill_work = work_before;
            let others: Vec<FormulaId> = memo.unfinished.missing_ids().filter(&waits_for).collect();
            if !others.is_empty() {
                memo.unfinished.take_missing();
                break Err(others);
            }
            self.finish_missing(id, affected, memo);
        };
        memo.visiting.remove(id);
        result
    }

    /// Evaluates the `anchor`, installs its spill, and records in the
    /// settle what changed and which anchors may spill now. `early` is its result
    /// when it ran already.
    fn settle_array_anchor(
        &mut self,
        id: FormulaId,
        anchor: PendingAnchor,
        early: Option<Result<EvalMatrix, FormulaError>>,
        affected: &mut FormulaWork,
        memo: &mut FormulaResults,
        settle: &mut SpillSettle,
    ) {
        let key = anchor.key;
        let local = key.local();
        let sheet = key.sheet;
        let first_change = settle.changes.len();
        let first_again = settle.again.len();
        let shown_before = self.shown_at(key);
        let data = &mut self.sheets[sheet];
        data.spill
            .vacate(local, &mut data.cells, &mut settle.vacated_spill);

        let evaluated = early.unwrap_or_else(|| {
            let run = self.evaluate_spill(id, anchor, |_| false, affected, memo, settle);
            // It waits for none.
            run.unwrap_or(Err(FormulaError::Value))
        });

        let changed = match evaluated {
            // A reference that resolved to one cell is a plain value, as in
            // Excel: it owns no spill cell and spends none of the spill-owner
            // budget.
            Ok(matrix) if anchor.can_be_one_value && matrix.values.len() == 1 => {
                let data = &mut self.sheets[sheet];
                if data.spill.attempt(local).is_some() {
                    data.spill.forget(local, &mut data.cells);
                }
                memo.pull(id, cell_value(matrix.into_first()));
                Vec::new()
            }
            result => {
                if let Ok(matrix) = &result {
                    self.make_room(key, matrix, settle);
                }
                self.install_spill_result(key, result, &settle.vacated_spill, memo)
            }
        };
        if self.circular.is_iterating() {
            if let Some(value) = self.finish_runtime_formula(key, affected, memo) {
                memo.pull(id, value);
            }
        }
        // The anchor and any formula it pulled are written before the next
        // anchor runs, after its spill is installed.
        self.flush_pulled(memo);

        // With iteration, a loop's value differs each time it runs.
        let counts = !self.circular.is_iterating()
            || settle.vacated_spill.range().is_some()
            || self.sheets[sheet].spill.attempt(local).is_some();
        let shows_other = counts && self.shown_at(key) != shown_before;
        self.record_anchor_changes(key, changed, shows_other, settle);
        // Whatever ran until now, this formula included, did not see them.
        let ran = memo.waves.as_deref().map_or(0, |record| record.runs.len());
        for change in &mut settle.changes[first_change..] {
            change.after = ran;
        }
        for again in &mut settle.again[first_again..] {
            again.after = ran;
        }
    }

    /// The stored result of the formula at `key`.
    fn shown_at(&self, key: AbsCellKey) -> Option<(u8, u64)> {
        let cells = &self.sheets[key.sheet].cells;
        let index = cells.index(key.row as usize, key.column as usize);
        cells.calculated_cell_at(index)
    }

    /// Runs the anchor's formula once, and keeps what it read through OFFSET and
    /// INDIRECT.
    #[inline(always)]
    fn run_anchor(
        &self,
        id: FormulaId,
        anchor: PendingAnchor,
        pass: &mut EvalPass<'_>,
        settle: &mut SpillSettle,
    ) -> Result<EvalMatrix, FormulaError> {
        let PendingAnchor {
            key,
            can_be_one_value,
        } = anchor;
        // The entry is read in place: evaluating anchors changes values and
        // spills, never formulas.
        let entry = self.formula_slots.get(id).ok_or(FormulaError::Ref)?;
        let Some(stored_ast) = &entry.ast else {
            return Err(entry.source_error().unwrap_or(FormulaError::Value));
        };
        #[cfg(test)]
        FORMULA_EVALUATIONS.with(|count| count.set(count.get() + 1));
        let _origin = FormulaOriginGuard::push(key.local());
        let calculation = not_loaded::Calculation::start();
        let record = pass.results.waves.as_deref_mut();
        let run = record
            .filter(|_| entry.volatile() || entry.reads_at_runtime())
            .map(|waves| waves.start(id, entry, &self.random));
        let result = if can_be_one_value {
            let resolved = self.resolve_spill_refs(stored_ast, key.sheet, pass, 0);
            self.evaluate_anchor(&resolved, anchor, pass, settle)
        } else {
            self.evaluate_anchor(stored_ast, anchor, pass, settle)
        };
        if let (Some(waves), Some(run)) = (pass.results.waves.as_deref_mut(), run) {
            waves.finish(run, &self.random);
        }
        let result = calculation.settle(result);
        if !can_be_one_value {
            return result;
        }

        // OFFSET or INDIRECT chose the formula's own cell, or one on a loop.
        // As in Excel, that comes before cells that block the spill.
        let circular = Value::Error(FormulaError::Circular);
        result.and_then(|matrix| {
            if matrix.values.contains(&circular) {
                Err(FormulaError::Circular)
            } else {
                Ok(matrix)
            }
        })
    }

    /// The matrix the `anchor`'s formula `ast` evaluates to, charged to the
    /// settle's `spill_work` budget.
    #[inline(always)]
    fn evaluate_anchor(
        &self,
        ast: &Ast,
        anchor: PendingAnchor,
        pass: &mut EvalPass<'_>,
        settle: &mut SpillSettle,
    ) -> Result<EvalMatrix, FormulaError> {
        let PendingAnchor {
            key,
            can_be_one_value,
        } = anchor;
        let output_sheet = key.sheet;
        let size_bound = self.spill_bound(ast, output_sheet);
        let spill_work = &mut settle.spill_work;
        match size_bound {
            Some(bound) => {
                bound.refuse_too_large()?;
                let charged = bound.cells().unwrap_or(1);
                let Some(total) = dynamic_recompute_within_limit(*spill_work, charged) else {
                    return Err(FormulaError::Num);
                };
                *spill_work = total;
                let _origin = FormulaOriginGuard::push(key.local());
                // The formula tells an array, but the calculation can still
                // leave one value: once spill references are resolved, or
                // for a LET too long to write out.
                let (evaluated, built) = count_cells_built(|| {
                    match self.eval_dynamic_array(ast, output_sheet, pass, 0) {
                        Some(result) => result,
                        None => match self.eval_ast(ast, output_sheet, pass, 0) {
                            Value::Error(error) => Err(error),
                            value @ (Value::Number(_)
                            | Value::Text(_)
                            | Value::Bool(_)
                            | Value::Blank) => Ok(EvalMatrix::new(1, 1, vec![value])),
                        },
                    }
                });

                let uncharged = match &evaluated {
                    Ok(matrix) => {
                        debug_assert!(
                            bound.holds(matrix.rows, matrix.columns),
                            "a spill has the size its formula tells"
                        );
                        matrix.values.len().saturating_sub(charged)
                    }
                    // An array refused only once its source was built costs
                    // what a spill of that source costs.
                    Err(FormulaError::Num) if bound.cells().is_none() => built,
                    Err(_) => 0,
                };

                // An overrun spends the whole budget, so later formulas of the
                // pass fail before reading their ranges.
                let total = dynamic_recompute_within_limit(*spill_work, uncharged);
                *spill_work = total.unwrap_or(usize::MAX);
                total.ok_or(FormulaError::Num).and(evaluated)
            }
            // Resolving a missing spill removes its array marker. Keep the
            // scalar expression's error instead of replacing it.
            None => match self.eval_ast(ast, output_sheet, pass, 0) {
                Value::Error(error) => Err(error),
                // A runtime reference that resolved to one cell can leave a
                // scalar expression; its value is the result.
                value @ (Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank)
                    if can_be_one_value =>
                {
                    Ok(EvalMatrix::new(1, 1, vec![value]))
                }
                Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => {
                    Err(FormulaError::Value)
                }
            },
        }
    }

    /// Records what installing the anchor `key` changed: the anchors its
    /// vacated range may let spill, the cells it cleared, and the spill
    /// change readers of `A1#` and of the spilled cells see.
    #[inline(always)]
    fn record_anchor_changes(
        &mut self,
        key: AbsCellKey,
        changed: Vec<(u32, u32)>,
        shows_other: bool,
        settle: &mut SpillSettle,
    ) {
        let local = key.local();
        let output_sheet = key.sheet;
        let vacated_range = settle.vacated_spill.range();
        // Formulas that use `A1#` read only the anchor cell, so it counts as
        // changed with its range and its spilled cells, too.
        let installed_range = self.sheets[output_sheet].spill.installed(local);

        // Attempts blocked by the vacated range may spill now. A spill that
        // comes back over the same range still blocks them, and a
        // one-cell spill vacates only its anchor, which keeps its formula;
        // skipping the scan then keeps recalculating many volatile spills
        // (OFFSET, INDIRECT) linear.
        if let Some(vacated) =
            vacated_range.filter(|range| installed_range != Some(*range) && !range.is_anchor_only())
        {
            let colliding = self.sheets[output_sheet]
                .spill
                .anchors_colliding_with(local, vacated);

            self.run_again(output_sheet, colliding, settle);
        }

        // The install reported the cells whose value changed; the vacated cells
        // it did not write back were cleared.
        let cleared = settle.vacated_spill.cleared_outside(installed_range);
        if !cleared.is_empty() {
            self.note_spill_change(output_sheet, cleared, None, settle);
        }

        let is_resized = installed_range != vacated_range;
        if self.keeps_spill_holders && is_resized {
            settle.note_resize(key, vacated_range);
        }
        if is_resized || shows_other || !changed.is_empty() {
            self.note_spill_change(output_sheet, changed, Some(local), settle);
        }
    }

    /// Has the spills of `anchors` run after this one.
    #[inline(never)]
    pub(super) fn run_again(
        &self,
        sheet: SheetHandle,
        anchors: Vec<CellKey>,
        settle: &mut SpillSettle,
    ) {
        let ids = anchors
            .into_iter()
            .filter_map(|anchor| self.sheets[sheet].formulas.id(anchor));
        settle.again.extend(ids.map(|id| RunAgain { id, after: 0 }));
    }

    /// Has the readers of the spilled `cells`, and of `anchor` with its `A1#`, run
    /// after this change.
    #[inline(never)]
    pub(super) fn note_spill_change(
        &mut self,
        sheet: SheetHandle,
        cells: Vec<CellKey>,
        anchor: Option<CellKey>,
        settle: &mut SpillSettle,
    ) {
        if !cells.is_empty() {
            self.record_recalculated_cells(sheet, &cells);
            let formulas = &mut self.sheets[sheet].formulas;
            formulas.mark_cells_dirty(cells.iter().copied());
            settle.seeded_sheets.insert(sheet);
        }

        let first_cell = settle.changed_cells.len();
        settle.changed_cells.extend(cells);
        settle.changed_cells.extend(anchor);
        if let Some(bounds) = cells_bounds(sheet, &settle.changed_cells[first_cell..]) {
            settle.changes.push(SpillChange {
                first_cell,
                bounds,
                after: 0,
            });
        }
    }

    fn install_spill_result(
        &mut self,
        key: AbsCellKey,
        result: Result<EvalMatrix, FormulaError>,
        vacated: &VacatedSpill,
        results: &mut FormulaResults,
    ) -> Vec<(u32, u32)> {
        let sheet = key.sheet;
        let local = key.local();
        let Some(id) = self.formula_id(key) else {
            return Vec::new();
        };
        let matrix = match result {
            Ok(matrix) => matrix,
            Err(error) => {
                let data = &mut self.sheets[sheet];
                data.spill.forget(local, &mut data.cells);
                results.pull(id, Value::Error(error));
                return Vec::new();
            }
        };
        let Some(range) = SpillRange::new(local, matrix.rows, matrix.columns) else {
            let data = &mut self.sheets[sheet];
            data.spill.forget(local, &mut data.cells);
            results.pull(id, Value::Error(FormulaError::Num));
            return Vec::new();
        };

        let meets_table = self.spill_meets_table(sheet, range);
        let data = &mut self.sheets[sheet];
        if meets_table {
            data.spill.register_attempt(range);
            data.spill.compact(&mut data.cells);
            results.pull(id, Value::Error(FormulaError::Spill));
            return Vec::new();
        }

        if let Err(error) = data.spill.admit(range, &mut data.cells, &data.formulas) {
            results.pull(id, Value::Error(error));
            return Vec::new();
        }

        let current_owner_cells = self.sheets.iter().try_fold(0usize, |total, data| {
            total.checked_add(data.spill.owner_count())
        });
        let within_budget = current_owner_cells
            .and_then(|total| total.checked_add(matrix.values.len()))
            .is_some_and(|owners| self.limits.admit_spilled(owners));
        let data = &mut self.sheets[sheet];
        if !within_budget {
            data.spill.compact(&mut data.cells);
            results.pull(id, Value::Error(FormulaError::Num));
            return Vec::new();
        }
        if !data.spill.reserve(range, &mut data.cells) {
            results.pull(id, Value::Error(FormulaError::Num));
            return Vec::new();
        }

        let first = cell_value(matrix.values.first().cloned().unwrap_or(Value::Blank));
        results.pull(id, first);
        let strings = &mut self.strings;
        let value_at = |offset: usize| spilled_slot(strings, &matrix.values[offset]);
        if vacated.owned_cells() == 0 {
            data.spill.install(range, &mut data.cells, value_at)
        } else {
            data.spill
                .reinstall(range, &mut data.cells, vacated, value_at)
        }
    }
}

const fn ranges_meet(left: CellRange, right: CellRange) -> bool {
    left.sheet.raw() == right.sheet.raw()
        && left.row_start <= right.row_end
        && right.row_start <= left.row_end
        && left.col_start <= right.col_end
        && right.col_start <= left.col_end
}

const fn one_cell(cell: AbsCellKey) -> CellRange {
    CellRange::new(cell.sheet, cell.row, cell.column, cell.row, cell.column)
}

const fn spill_cells(sheet: SheetHandle, range: SpillRange) -> CellRange {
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
