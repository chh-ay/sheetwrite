//! Runs the formulas that spill, and those they need, in waves.
//!
//! What a spill fills is known only once it ran, so no order is right for sure
//! beforehand. A wave runs its formulas in the order that the cells held before
//! suggest, and a formula that meets one without a result waits for it. A cell
//! that turns out to be filled only later is not final yet: whoever read it runs
//! in the next wave, with everything that used it. The other formulas run once,
//! after the last wave.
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

use super::spill_loops::Phase;
use crate::calculate::dependency::circular_components;
use crate::calculate::dependency::visit_direct_readers;
use crate::calculate::dependency::ChosenReads;
use crate::calculate::dependency::Counts;
use crate::calculate::dependency::SpillEdges;
use crate::calculate::formula_slots::FormulaBits;
use crate::calculate::rectangles::Rectangles;
use crate::calculate::reference::RuntimeReads;
use crate::calculate::*;
use crate::value::sorting::key96;
use crate::value::sorting::sort_by_key96;

/// Takes a formula that reads a cell and the number beside that cell, and
/// returns the cells whose readers to visit next.
type VisitReader<'a> = dyn FnMut(FormulaId, u32) -> Option<CellRange> + 'a;

/// A formula that a wave runs as a spill.
#[derive(Clone, Copy)]
pub(in crate::calculate) struct PendingAnchor {
    pub(super) id: FormulaId,
    pub(super) key: AbsCellKey,
    /// Whether the result can be one value instead of an array: the formula
    /// reads a spill, or it has one from before an edit left it no array.
    pub(super) can_be_one_value: bool,
}

/// The spills of a wave.
#[derive(Default)]
pub(in crate::calculate) struct WaveSpills {
    /// In cell order, with the cells each will probably fill.
    pub(super) reach: Vec<(CellRange, FormulaId)>,
    ids: FormulaBits,
    can_be_one_value: FormulaBits,
}

impl WaveSpills {
    pub(super) fn ids(&self) -> impl Iterator<Item = FormulaId> + '_ {
        self.reach.iter().map(|&(_, id)| id)
    }

    /// Has `id`, which holds no spill, run as an ordinary formula.
    pub(in crate::calculate) fn remove(&mut self, id: FormulaId) {
        self.ids.remove(id);
    }
}

impl CellStore {
    /// Runs the spills of the pass until none has to run again, and adds the
    /// formulas that their cells reach to it. Returns `false` when the
    /// dependency index went away, which ends the pass.
    #[inline(never)]
    pub(super) fn settle_spills(
        &mut self,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> bool {
        let mut wave = FormulaWork::default();
        wave.extend(affected.ids());
        loop {
            let spills = self.spills_of(&wave);
            let waves = results.waves();
            let loops = match waves.swing.phase() {
                _ if spills.reach.is_empty() => self.loops_through_spills(waves),
                Phase::Swinging => self.swinging_spills(&spills, waves),
                Phase::Settling | Phase::Watched => Vec::new(),
            };

            let mut still_waiting = FormulaWork::default();
            if !loops.is_empty() {
                self.break_loops(loops, affected, results);
                let looping = &results.waves().looping;
                still_waiting.extend(wave.ids().filter(|&id| !looping.contains(id)));
            } else if spills.reach.is_empty() {
                return true;
            } else {
                results.waves().spills = spills;
                self.run_wave(&wave, affected, results);
            }
            let Some(next) = self.next_wave(still_waiting, affected, results) else {
                return false;
            };
            wave = next;
        }
    }

    /// The formulas of `wave` that give an array with a known bound, or still
    /// hold a spill.
    pub(super) fn spills_of(&self, wave: &FormulaWork) -> WaveSpills {
        let mut spills = WaveSpills::default();
        for id in wave.ids() {
            let formula = self.formula_slots.get(id);
            let Some((entry, key)) = formula.zip(self.formula_slots.location(id)) else {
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
            let cells = expected.map_or_else(
                || CellRange::of_cell(key),
                |range| spill_cells(key.sheet, range),
            );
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

    /// Whether `id` gives an array in this wave, or has a spill to give up.
    pub(in crate::calculate) fn has_array(&self, id: FormulaId, results: &FormulaResults) -> bool {
        self.pending_anchor(id, results)
            .is_some_and(|anchor| !anchor.can_be_one_value || self.held_cells(id).is_some())
    }

    /// The spill that formula `id` runs as in this wave.
    pub(in crate::calculate) fn pending_anchor(
        &self,
        id: FormulaId,
        results: &FormulaResults,
    ) -> Option<PendingAnchor> {
        let spills = &results.waves.as_deref()?.spills;
        if !spills.ids.contains(id) {
            return None;
        }
        Some(PendingAnchor {
            id,
            key: self.formula_slots.location(id)?,
            can_be_one_value: spills.can_be_one_value.contains(id),
        })
    }

    /// Runs the spills of the wave and the formulas of `wave` that they need,
    /// each after those it may read. The formulas of a loop run row by row: a
    /// spill may turn out smaller than it could be, so this alone is no circular
    /// reference.
    #[inline(never)]
    fn run_wave(
        &mut self,
        wave: &FormulaWork,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) {
        let waves = results.waves();
        waves.start_wave();
        let Some(index) = self.graph.index() else {
            return;
        };
        let nodes: Vec<FormulaId> = wave.ids().collect();
        let roots: Vec<FormulaId> = waves.spills.ids().collect();
        let edges = SpillEdges {
            reach: &Rectangles::new(waves.spills.reach.clone()),
            chosen: &waves.chosen,
            counts: Counts::Possible,
        };
        let slots = &self.formula_slots;
        let components = circular_components(slots, index, &nodes, &roots, Some(edges));

        // Those on or behind a loop of written references have their result.
        for id in roots {
            if results.is_settled(id) {
                self.empty_spill(id, results.waves());
            }
        }
        for (members, is_loop) in components.iter() {
            results.waves().may_loop |= is_loop;
            match self.circular.limits() {
                Some(limits) if is_loop => {
                    let ids: Vec<FormulaId> = self.formula_ids(members).collect();
                    self.settle_written_loops(&ids, limits, affected, results);
                }
                _ => self.run_formulas(members, affected, results),
            }
        }

        if matches!(results.waves().swing.phase(), Phase::Watched) {
            self.note_wanted_ranges(results.waves());
        }
    }

    /// Keeps the range that each spill of the wave wanted.
    fn note_wanted_ranges(&self, waves: &mut Waves) {
        for &(cells, id) in &waves.spills.reach {
            let anchor = (cells.row_start, cells.col_start);
            let Some(range) = self.sheets[cells.sheet].spill.attempt(anchor) else {
                continue;
            };
            let wanted = spill_cells(cells.sheet, range);
            let all = &mut waves.swing.wanted;
            let ranges = &mut all.get_or_insert(id, RuntimeReads::default()).ranges;
            if !ranges.contains(&wanted) {
                ranges.push(wanted);
            }
        }
    }

    /// The formulas that have to run after the last wave: `wave`, those that
    /// read a cell before it was final, and all that used one of them. `None`
    /// without a dependency index.
    fn next_wave(
        &mut self,
        mut wave: FormulaWork,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> Option<FormulaWork> {
        let index = self.graph.index()?;
        let waves = results.waves();
        let choosers = choosers_of(&waves.chosen);
        let changed = std::mem::take(&mut waves.changed);
        let mut again = std::mem::take(&mut waves.again);
        let found_loops = std::mem::take(&mut waves.found_loops);
        visit_direct_readers(index, &found_loops, &mut |id, clock| {
            if !self.circular.formulas().contains(id) {
                again.push((id, clock));
            }
        });
        let mut add_early = |id, clock| {
            if !results.waves().ran_by(id, clock) || !results.has_to_run(id, affected) {
                return None;
            }
            wave.insert(id);
            self.formula_slots.location(id).map(CellRange::of_cell)
        };

        // The readers of a range come once, so its last change comes first.
        let mut cells = Vec::new();
        for (id, clock) in again {
            push_cells(&mut cells, add_early(id, clock), u32::MAX);
        }
        cells.extend(changed.into_iter().rev());
        self.follow_readers(&choosers, cells, &mut add_early);

        // Written references alone can close a loop, whatever its cells hold.
        if !wave.is_empty() && !self.circular.is_iterating() {
            self.order_affected(&wave, results);
            self.flush_circular(results);
        }
        Some(wave)
    }

    /// Calls `visit` for each formula that reads one of `cells`, by a written
    /// reference or by one that OFFSET or INDIRECT chose, with the number beside
    /// that cell. Goes on with the readers of the cells that `visit` returns.
    #[inline(never)]
    pub(super) fn follow_readers(
        &self,
        choosers: &Rectangles<FormulaId>,
        mut cells: Vec<(AbsCellKey, u32)>,
        visit: &mut VisitReader<'_>,
    ) {
        let Some(index) = self.graph.index() else {
            return;
        };

        while !cells.is_empty() {
            let mut next = Vec::new();
            let mut visit_one = |id, number| push_cells(&mut next, visit(id, number), u32::MAX);
            for &(cell, number) in &cells {
                let choosing = choosers.all_meeting(CellRange::of_cell(cell));
                choosing.for_each(|id| visit_one(id, number));
            }
            visit_direct_readers(index, &cells, &mut visit_one);
            cells = next;
        }
    }
}

impl Waves {
    fn start_wave(&mut self) {
        self.swing.waves += 1;
        self.swing.spills.extend(self.spills.ids());
        if matches!(self.swing.phase(), Phase::Watched) {
            let clock = self.clock();
            self.swing.watched_from.get_or_insert(clock);
        }
    }
}

impl FormulaResults {
    /// Takes back the result of `id`, or adds it to the pass. `false` when it
    /// has yet to run anyway, or shows a loop for good.
    fn has_to_run(&mut self, id: FormulaId, affected: &mut FormulaWork) -> bool {
        if affected.insert(id) {
            return true;
        }
        if !self.has(id) || self.waves().looping.contains(id) {
            return false;
        }

        self.unsettle(id);
        self.waves().may_loop = true;
        true
    }
}

/// Adds each cell of `cells_of`, with `number` beside it.
#[inline(never)]
pub(super) fn push_cells(
    cells: &mut Vec<(AbsCellKey, u32)>,
    cells_of: Option<CellRange>,
    number: u32,
) {
    let Some(area) = cells_of else {
        return;
    };
    for row in area.row_start..=area.row_end {
        for column in area.col_start..=area.col_end {
            cells.push((AbsCellKey::from_local(area.sheet, (row, column)), number));
        }
    }
}

pub(in crate::calculate) const fn spill_cells(sheet: SheetHandle, range: SpillRange) -> CellRange {
    let rect = range.rect();
    CellRange::new(
        sheet,
        rect.row_start,
        rect.col_start,
        rect.row_end,
        rect.col_end,
    )
}

/// Finds the formulas that `chosen` lists by the cells of their ranges.
#[inline(never)]
pub(super) fn choosers_of(chosen: &ChosenReads) -> Rectangles<FormulaId> {
    let mut choices = Vec::new();
    for (id, reads) in chosen.iter() {
        for &range in &reads.ranges {
            choices.push((range, *id));
        }
    }
    Rectangles::new(choices)
}
