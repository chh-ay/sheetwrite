//! Loops that close through the cells of a spill: how they are found, and what
//! their spills show.

use super::waves::{choosers_of, push_cells, spill_cells, WaveSpills};
use crate::calculate::dependency::circular_components;
use crate::calculate::dependency::ChosenReads;
use crate::calculate::dependency::Counts;
use crate::calculate::dependency::SpillEdges;
use crate::calculate::formula_slots::FormulaBits;
use crate::calculate::rectangles::Rectangles;
use crate::calculate::reference::RuntimeReads;
use crate::calculate::*;

type SpilledValues = (Option<CellRange>, Vec<Value>);

/// A loop that closes through the cells of a spill.
pub(super) struct SpillLoop {
    /// All its formulas, row by row.
    formulas: Vec<FormulaId>,
    spills: Vec<FormulaId>,
    /// Whether a spill of it has a range. Otherwise OFFSET or INDIRECT closed it
    /// between single cells.
    has_ranges: bool,
}

/// The waves since the last loop was broken.
#[derive(Default)]
pub(super) struct Swing {
    pub(super) waves: usize,
    pub(super) spills: FormulaWork,
    /// The clock when the waves came to be watched. Since then, every range that a
    /// spill wanted, and everything that formulas chose.
    pub(super) watched_from: Option<u32>,
    pub(super) wanted: ChosenReads,
    pub(super) chosen: ChosenReads,
}

pub(super) enum Phase {
    Settling,
    /// More waves than spills: what still runs is on or behind a loop.
    Watched,
    Swinging,
}

impl Swing {
    pub(super) const fn phase(&self) -> Phase {
        // One wave for each spill is enough without a loop. The few more spare
        // small sheets, where evictions take turns, a search for loops.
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

impl CellStore {
    /// The loops that the cells of spills close, now that no formula has to run
    /// again.
    pub(super) fn loops_through_spills(&self, waves: &mut Waves) -> Vec<SpillLoop> {
        // A loop that gives what its cells show already changes none of them. It
        // needs a new reference to close it: one of a formula that was just
        // written, or one that OFFSET or INDIRECT chose.
        let has_new_edges = waves.has_new_formulas || waves.chosen.iter().next().is_some();
        if !std::mem::take(&mut waves.may_loop) && !has_new_edges {
            return Vec::new();
        }

        // Those that use a spill didn't run when its cells stayed as they were.
        let mut candidates = FormulaWork::default();
        if has_new_edges {
            self.add_with_readers(waves.ran.ids(), waves, &mut candidates);
        } else {
            candidates.extend(waves.ran.ids());
        }

        let mut filled = Vec::new();
        for id in candidates.ids() {
            filled.extend(self.held_cells(id).map(|cells| (cells, id)));
        }
        if filled.is_empty() {
            return Vec::new();
        }
        let edges = SpillEdges {
            reach: &Rectangles::new(filled),
            chosen: &waves.chosen,
            counts: Counts::ProvenOfOthers,
        };
        self.loops_among(candidates, edges, waves, &FormulaWork::default())
    }

    /// Whether a dirty cell of the `seeds` sheets holds a formula.
    pub(super) fn has_edited_formula(&self, seeds: &[SheetHandle]) -> bool {
        seeds.iter().any(|&sheet| {
            let formulas = &self.sheets[sheet].formulas;
            match formulas.dirty_seeds() {
                DirtySeeds::All | DirtySeeds::Ranges(_) => true,
                DirtySeeds::Cells(mut cells) => cells.any(|&cell| formulas.id(cell).is_some()),
            }
        })
    }

    /// The cells that the spill `id` fills, its own among them.
    pub(in crate::calculate) fn held_cells(&self, id: FormulaId) -> Option<CellRange> {
        let key = self.formula_slots.location(id)?;
        let range = self.sheets[key.sheet].spill.installed(key.local())?;
        Some(spill_cells(key.sheet, range))
    }

    /// Adds `ids` to `found`, and every formula that uses one of them, directly
    /// or through others.
    fn add_with_readers(
        &self,
        ids: impl Iterator<Item = FormulaId>,
        waves: &Waves,
        found: &mut FormulaWork,
    ) {
        let area_of = |id| {
            let own = self.formula_slots.location(id).map(CellRange::of_cell);
            self.held_cells(id).or(own)
        };
        let mut cells = Vec::new();
        for id in ids.filter(|&id| found.insert(id)) {
            push_cells(&mut cells, area_of(id), 0);
        }
        self.follow_readers(&choosers_of(&waves.chosen), cells, &mut |id, _| {
            area_of(id).filter(|_| found.insert(id))
        });
    }

    /// The spills that never settle: in a loop of everything they and their
    /// readers wanted while the waves were watched.
    pub(super) fn swinging_spills(&self, spills: &WaveSpills, waves: &mut Waves) -> Vec<SpillLoop> {
        let mut chosen = std::mem::take(&mut waves.swing.chosen);
        for (id, wanted) in waves.swing.wanted.iter() {
            let all = chosen.get_or_insert(*id, RuntimeReads::default());
            all.ranges.extend(&wanted.ranges);
        }
        let edges = SpillEdges {
            reach: &choosers_of(&waves.swing.wanted),
            chosen: &chosen,
            counts: Counts::ProvenOfOthers,
        };
        let watched_from = waves.swing.watched_from.unwrap_or_default();
        let ran = waves.ran.ids();
        let mut still_ran = FormulaWork::default();
        still_ran.extend(ran.filter(|&id| !waves.ran_by(id, watched_from)));
        let loops = self.loops_among(still_ran, edges, waves, &waves.swing.spills);
        if !loops.is_empty() {
            return loops;
        }

        let alone = spills.ids().map(|id| SpillLoop {
            formulas: vec![id],
            spills: vec![id],
            has_ranges: true,
        });
        alone.collect()
    }

    /// The loops among the formulas `ran` with one of the `spills`, or with one
    /// that has cells in `edges`, without those that already show a loop: they
    /// read nothing any more.
    #[inline(never)]
    fn loops_among(
        &self,
        ran: FormulaWork,
        edges: SpillEdges<'_>,
        waves: &Waves,
        spills: &FormulaWork,
    ) -> Vec<SpillLoop> {
        let Some(index) = self.graph.index() else {
            return Vec::new();
        };
        let mut open: Vec<FormulaId> = ran.into_iter().collect();
        open.retain(|&id| !waves.looping.contains(id));
        let components = circular_components(&self.formula_slots, index, &open, &open, Some(edges));

        let mut holding = FormulaBits::default();
        for id in edges.reach.values() {
            holding.insert(id);
        }
        let mut loops = Vec::new();
        for (members, _) in components.iter().filter(|&(_, is_loop)| is_loop) {
            let formulas: Vec<FormulaId> = self.formula_ids(members).collect();
            let has_ranges = formulas.iter().any(|&id| holding.contains(id));
            let mut of_loop = formulas.clone();
            of_loop.retain(|&id| spills.contains(id) || holding.contains(id));
            if !of_loop.is_empty() {
                loops.push(SpillLoop {
                    formulas,
                    spills: of_loop,
                    has_ranges,
                });
            }
        }
        loops
    }

    /// Clears the spills of `loops`.
    #[inline(never)]
    pub(super) fn break_loops(
        &mut self,
        loops: Vec<SpillLoop>,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        let waves = results.waves();
        waves.swing = Swing::default();
        // A loop behind one that iterates now has to read its new values first,
        // and is found again.
        let mut behind = FormulaWork::default();
        for spill_loop in loops {
            let SpillLoop {
                formulas, spills, ..
            } = &spill_loop;
            let waves = results.waves();
            let mut came_back = true;
            for &id in spills {
                came_back &= !waves.restarted.insert(id);
            }
            if !came_back {
                self.restart(spills, waves);
                continue;
            }

            let is_alone = spills.len() == formulas.len();
            let iterates_with = self.circular.limits().filter(|_| !is_alone);
            if iterates_with.is_some() && formulas.iter().any(|&id| behind.contains(id)) {
                continue;
            }
            if let Some(limits) = iterates_with {
                self.add_with_readers(formulas.iter().copied(), waves, &mut behind);
                self.iterate_spill_loop(&spill_loop, limits, results, affected);
            } else {
                self.show_loop(&spill_loop, results);
            }
            affected.extend(formulas.iter().copied());
            if spill_loop.has_ranges {
                self.circular.add_spill_loop(spill_loop.formulas);
            }
        }
    }

    /// Clears `spills` and has them run again.
    fn restart(&mut self, spills: &[FormulaId], waves: &mut Waves) {
        for &id in spills {
            self.empty_spill(id, waves);
            self.store_formula_result(id, Value::Blank);
            waves.run_again(id);
        }
    }

    /// Gives the formulas of a loop that don't spill the 0 that Excel shows
    /// there. Its spills read it as that number. A loop of spills alone has
    /// none, so there the spills show 0.
    fn show_loop(&mut self, spill_loop: &SpillLoop, results: &mut FormulaResults) {
        let SpillLoop {
            formulas, spills, ..
        } = spill_loop;
        self.restart(spills, results.waves());
        let is_alone = spills.len() == formulas.len();
        let (shown, ends) = if is_alone {
            (Value::Error(FormulaError::Circular), spills.clone())
        } else {
            let mut others = formulas.clone();
            others.retain(|id| !spills.contains(id));
            (Value::Number(0.0), others)
        };
        for id in ends {
            results.waves().looping.insert(id);
            self.note_result_change(id, results.waves());
            self.settle_result(id, shown.clone(), results);
        }
    }

    /// Sweeps a loop from empty cells until it settles, and keeps its values for
    /// the rest of the pass, so the result doesn't depend on what the loop held
    /// before.
    fn iterate_spill_loop(
        &mut self,
        spill_loop: &SpillLoop,
        limits: IterationLimits,
        results: &mut FormulaResults,
        affected: &FormulaWork,
    ) {
        let SpillLoop {
            formulas, spills, ..
        } = spill_loop;
        let mut work = FormulaWork::default();
        work.extend(spills.iter().copied());
        results.waves().spills = self.spills_of(&work);
        for &id in formulas {
            let start = if work.contains(id) {
                self.empty_spill(id, results.waves());
                Value::Blank
            } else {
                Value::Number(0.0)
            };
            self.settle_result(id, start, results);
        }

        // Excel gives a loop with a spill one sweep more: with a limit of 100,
        // one that swings between two states ends in the state after 101.
        let locations = formulas.iter().map(|&id| self.formula_slots.location(id));
        let members: Vec<AbsCellKey> = locations.flatten().collect();
        self.sweep_loop(members, limits.max_iterations() + 1, affected, results);
        for &id in formulas {
            results.waves().looping.insert(id);
            self.note_result_change(id, results.waves());
        }
    }

    /// Runs the spill `id` once more for [`Self::sweep_loop`]. Whether its cells
    /// stayed the same and moved less than `limits` allow.
    pub(in crate::calculate) fn sweep_spill(
        &mut self,
        id: FormulaId,
        limits: IterationLimits,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> bool {
        let (area_before, before) = self.spilled_values(id);
        results.unsettle(id);
        self.run_spill(id, affected, results);
        let (area, after) = self.spilled_values(id);
        let mut cells = before.iter().zip(&after);
        area == area_before && !cells.any(|(last, next)| limits.moved(last, next))
    }

    /// The cells that the spill `id` fills, and their values.
    fn spilled_values(&self, id: FormulaId) -> SpilledValues {
        let area = self.held_cells(id);
        let mut cells = Vec::new();
        push_cells(&mut cells, area, 0);
        let values = cells.iter().map(|&(cell, _)| self.starting_value(cell));
        (area, values.collect())
    }

    fn note_result_change(&mut self, id: FormulaId, waves: &mut Waves) {
        if let Some(key) = self.formula_slots.location(id) {
            self.note_spill_change(key, Vec::new(), waves.clock(), waves);
        }
    }

    /// Clears the spill of `id`, whose result is about to be another one or
    /// already is.
    pub(super) fn empty_spill(&mut self, id: FormulaId, waves: &mut Waves) {
        if let Some(key) = self.formula_slots.location(id) {
            self.clear_spill(key, waves.clock(), waves);
            let data = &mut self.sheets[key.sheet];
            data.spill.forget(key.local(), &mut data.cells);
        }
    }
}
