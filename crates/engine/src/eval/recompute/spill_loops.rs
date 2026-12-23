//! Loops that close through the cells of a spill: how they are found, and what
//! their spills show.

use super::waves::{spill_cells, PendingAnchors, RunAgain, SpillSettle};
use crate::eval::dependency::{circular_components, Counts, SpillEdges};
use crate::eval::rectangles::Rectangles;
use crate::eval::*;

/// A loop that closes through the cells of a spill.
pub(super) struct SpillLoop {
    formulas: Vec<FormulaId>,
    /// Those of its formulas that spill and don't show the loop yet.
    spills: Vec<FormulaId>,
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

    /// Clears the spills of `loops`.
    pub(super) fn break_loops(
        &mut self,
        loops: Vec<SpillLoop>,
        memo: &mut FormulaResults,
        settle: &mut SpillSettle,
    ) {
        settle.swing = Swing::default();
        if let Some(record) = memo.waves.as_deref_mut() {
            record.watched = None;
        }

        for spill_loop in loops {
            self.break_loop(spill_loop, memo, settle);
        }
    }

    /// Clears the spills of one loop and runs them again. If they were all
    /// cleared before, the loop shows a circular reference from now on.
    fn break_loop(
        &mut self,
        SpillLoop { formulas, spills }: SpillLoop,
        memo: &mut FormulaResults,
        settle: &mut SpillSettle,
    ) {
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

    /// Clears the spill of `key`, whose result is about to be another one or
    /// already is.
    pub(super) fn empty_spill(&mut self, key: AbsCellKey, settle: &mut SpillSettle) {
        self.evict_spill(key, key.local(), settle);
        self.note_spill_change(key.sheet, Vec::new(), Some(key.local()), settle);
    }
}
