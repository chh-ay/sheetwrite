//! Loops that close through the cells of a spill: how they are found, and what
//! their spills show.

use super::waves::{
    cells_of, spill_cells, PendingAnchors, Readers, RunAgain, SpillSettle, WavePass,
};
use crate::eval::dependency::{circular_components, ChosenReads, Counts, SpillEdges};
use crate::eval::rectangles::Rectangles;
use crate::eval::*;
use crate::graph::DirtyRect;

/// A loop that closes through the cells of a spill.
pub(super) struct SpillLoop {
    pub(super) spills: Vec<FormulaId>,
    /// Its formulas that don't spill.
    pub(super) others: Vec<FormulaId>,
    /// Whether a spill of it has a range. Otherwise OFFSET or INDIRECT closed it
    /// between single cells.
    has_ranges: bool,
}

/// The waves since the last loop was broken.
#[derive(Default)]
pub(super) struct Swing {
    pub(super) waves: usize,
    pub(super) spills: FormulaWork,
    /// The formulas that still ran while the waves were watched, and each
    /// range that a spill wanted then.
    pub(super) ran: FormulaWork,
    pub(super) wanted: FxHashSet<(CellRange, FormulaId)>,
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
    pub(super) fn loops_through_spills(
        &self,
        memo: &FormulaResults,
        settle: &mut SpillSettle,
    ) -> Vec<SpillLoop> {
        let (Some(index), Some(record)) = (self.graph.index(), memo.waves.as_deref()) else {
            return Vec::new();
        };
        // A loop that gives what its cells show already changes none of them. It
        // needs a new reference to close it: one of a formula that was just
        // written, or one that OFFSET or INDIRECT chose.
        let has_new_edges = settle.has_new_formulas || self.chose_a_formula(&record.chosen);
        if !std::mem::take(&mut settle.may_loop) && !has_new_edges {
            return Vec::new();
        }

        let held = |id| {
            let key = self.formula_slots.location(id)?;
            let range = self.sheets[key.sheet].spill.installed(key.local())?;
            Some((spill_cells(key.sheet, range), id))
        };

        let mut ran = FormulaWork::default();
        ran.extend(settle.ran.iter().copied());
        if !ran.ids().any(|id| held(id).is_some()) {
            return Vec::new();
        }
        if has_new_edges {
            self.add_readers_of_spills(&Readers::new(index, &record.chosen), &mut ran);
        }

        let filled: Vec<_> = ran.ids().filter_map(held).collect();
        let edges = SpillEdges {
            reach: &Rectangles::new(filled),
            chosen: &record.chosen,
            counts: Counts::Proven,
        };
        self.loops_with(index, (&ran, settle), edges, |id| held(id).is_some())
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

    /// Whether one of the `chosen` ranges holds a formula or a cell of a spill.
    fn chose_a_formula(&self, chosen: &ChosenReads) -> bool {
        let mut ranges = chosen.values().flat_map(|reads| &reads.ranges);
        ranges.any(|range| {
            let data = &self.sheets[range.sheet];
            let rect = DirtyRect {
                row_start: range.row_start,
                col_start: range.col_start,
                row_end: range.row_end,
                col_end: range.col_end,
            };
            let mut meets_spill = false;
            data.spill
                .for_each_anchor_intersecting(&[rect], |_| meets_spill = true);
            meets_spill
                || data
                    .formulas
                    .iter_in(rect, &self.formula_slots)
                    .next()
                    .is_some()
        })
    }

    /// The cells that the formula at `key` fills, its own among them.
    pub(super) fn cells_held_by(&self, key: AbsCellKey) -> CellRange {
        let range = self.sheets[key.sheet].spill.installed(key.local());
        range.map_or_else(
            || CellRange::of_cell(key),
            |held| spill_cells(key.sheet, held),
        )
    }

    /// Adds to `ran` every formula that uses a spill in it. These didn't run
    /// when the cells of the spill stayed as they were.
    fn add_readers_of_spills(&self, readers: &Readers<'_>, ran: &mut FormulaWork) {
        let mut added: Vec<FormulaId> = ran.ids().collect();
        while !added.is_empty() {
            let keys = added
                .iter()
                .filter_map(|&id| self.formula_slots.location(id));
            let areas = keys.map(|key| self.cells_held_by(key));
            let mut cells: Vec<AbsCellKey> = areas.flat_map(cells_of).collect();
            added = readers.of_cells(&mut cells);
            added.retain(|&id| ran.insert(id));
        }
    }

    /// The spills that never settle: in a loop of everything they and their
    /// readers wanted while the waves were watched.
    pub(super) fn swinging_spills(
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
        let mut looping = self.graph.index().map_or_else(Vec::new, |index| {
            self.loops_with(index, (&settle.swing.ran, settle), edges, |id| {
                settle.swing.spills.contains(id)
            })
        });

        if looping.is_empty() {
            let alone = spills.ids().filter(|&id| !settle.looping.contains(id));
            looping.extend(alone.map(|id| SpillLoop {
                spills: vec![id],
                others: Vec::new(),
                has_ranges: true,
            }));
        }
        looping
    }

    /// The loops with a spill among the formulas `among`, without those that
    /// already show a loop: they read nothing any more.
    fn loops_with(
        &self,
        index: &DepIndex,
        (among, settle): (&FormulaWork, &SpillSettle),
        edges: SpillEdges<'_>,
        is_spill: impl Fn(FormulaId) -> bool,
    ) -> Vec<SpillLoop> {
        let slots = &self.formula_slots;
        let open = among.ids().filter(|&id| !settle.looping.contains(id));
        let cells: Vec<AbsCellKey> = open.filter_map(|id| slots.location(id)).collect();
        let components = circular_components(&self.sheets, slots, index, &cells, Some(edges));
        let circular = components.iter().filter(|&(_, is_circular)| is_circular);
        let groups = circular.map(|(members, _)| {
            let ids = members.iter().filter_map(|&cell| self.formula_id(cell));
            ids.partition::<Vec<_>, _>(|&id| is_spill(id))
        });
        let with_spills: Vec<_> = groups.filter(|(spills, _)| !spills.is_empty()).collect();
        if with_spills.is_empty() {
            return Vec::new();
        }

        let holding: FxHashSet<FormulaId> = edges.reach.values().collect();
        let loops = with_spills.into_iter().map(|(spills, others)| {
            let has_ranges = spills.iter().any(|id| holding.contains(id));
            SpillLoop {
                spills,
                others,
                has_ranges,
            }
        });
        loops.collect()
    }

    /// Clears the spills of `loops`.
    pub(super) fn break_loops(&mut self, loops: Vec<SpillLoop>, pass: &mut WavePass<'_>) {
        pass.settle.swing = Swing::default();
        if let Some(record) = pass.results.waves.as_deref_mut() {
            record.watched = None;
        }

        for spill_loop in loops {
            let is_iterated = self.break_loop(spill_loop, pass);
            // A loop behind this one has to read its new values first, and is
            // found again.
            if is_iterated {
                break;
            }
        }
    }

    /// Clears the spills of one loop and runs them again. If they were all
    /// cleared before, the loop is iterated, or its other formulas show 0 from
    /// now on. A loop of spills alone has none, so there the spills show 0.
    /// Returns whether it iterated.
    fn break_loop(&mut self, spill_loop: SpillLoop, pass: &mut WavePass<'_>) -> bool {
        let SpillLoop { spills, others, .. } = &spill_loop;
        let mut came_back = true;
        for &id in spills {
            came_back &= !pass.settle.restarted.insert(id);
        }
        for &id in spills {
            let Some(key) = self.formula_slots.location(id) else {
                continue;
            };
            self.empty_spill(key, pass.settle);
            if came_back && others.is_empty() {
                pass.settle.looping.insert(id);
                pass.affected.insert(id);
                self.settle_result(id, Value::Error(FormulaError::Circular), pass.results);
            } else {
                self.store_formula_result(id, Value::Blank);
                pass.settle.again.push(RunAgain { id, after: 0 });
            }
        }
        if !came_back {
            return false;
        }

        let iterates_with = self.circular.limits().filter(|_| !others.is_empty());
        if let Some(limits) = iterates_with {
            self.iterate_spill_loop(&spill_loop, limits, pass);
        } else {
            for &id in others {
                self.show_loop_as_0(id, pass);
            }
        }
        if spill_loop.has_ranges {
            let formulas = [spill_loop.spills, spill_loop.others].concat();
            self.circular.add_spill_loop(formulas);
        }
        iterates_with.is_some()
    }

    /// Gives `id`, which doesn't spill, the 0 that Excel shows in a loop. The
    /// spills of the loop read it as that number.
    fn show_loop_as_0(&mut self, id: FormulaId, pass: &mut WavePass<'_>) {
        let Some(key) = self.formula_slots.location(id) else {
            return;
        };
        pass.settle.looping.insert(id);
        pass.affected.insert(id);
        self.settle_result(id, Value::Number(0.0), pass.results);
        self.note_spill_change(key.sheet, Vec::new(), Some(key.local()), pass.settle);
    }

    /// Clears the spill of `key`, whose result is about to be another one or
    /// already is.
    pub(super) fn empty_spill(&mut self, key: AbsCellKey, settle: &mut SpillSettle) {
        self.evict_spill(key, key.local(), settle);
        self.note_spill_change(key.sheet, Vec::new(), Some(key.local()), settle);
    }
}
