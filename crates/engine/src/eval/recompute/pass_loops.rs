//! What a pass knows about the loops that close through spills.

use crate::formula_slots::{FormulaBits, FormulaId, FormulaMap};
use crate::types::{CellRange, Value};

/// What [`Self::join`] put together stays together, also when the cells of the spills
/// change, so the pass ends: such loops only grow, and those that open others without
/// a way back form no circle.
#[derive(Default)]
pub(crate) struct PassLoops {
    /// Spills in a loop that started again from empty cells.
    restarted: FormulaBits,
    /// All cells that a spill in a loop wanted.
    wanted: FormulaMap<Option<CellRange>>,
    /// Spills beside a loop whose wanted cells had their readers run again.
    announced: FormulaBits,
    /// Formulas that ran before a loop beside them, since a spill last started again
    /// or a loop was opened by another one.
    let_first: FormulaBits,
    /// Formulas whose result stays until a spill outside their loop changes what
    /// they read.
    closed: FormulaBits,
    /// What the formulas of loops that iterate showed before the pass.
    starts: FormulaMap<Option<Value>>,

    /// The loops that [`Self::join`] made: of each formula, and their members.
    loop_of: FormulaMap<usize>,
    members: Vec<Vec<FormulaId>>,
    /// Which of the settled loops, counted up, each formula is in; 0 for none.
    settled_in: FormulaMap<usize>,
    settled_count: usize,
    /// Settled loops that ran again: the formula in the loop, and the spill outside
    /// it that changed what the formula read.
    opened: Vec<(FormulaId, FormulaId)>,
    /// One of `opened` that happened again: that loop and the spill take turns.
    opened_again: Option<(FormulaId, FormulaId)>,
}

impl PassLoops {
    /// Records that the spill `id` starts again from empty cells. `false` when it did
    /// before.
    pub(super) fn restart(&mut self, id: FormulaId) -> bool {
        let is_first = self.restarted.insert(id);
        if is_first {
            self.let_first = FormulaBits::default();
        }
        is_first
    }

    pub(super) fn has_restarted(&self, id: FormulaId) -> bool {
        self.restarted.contains(id)
    }

    /// Records that the readers of the cells `id` wants run again. `false` when they
    /// did before.
    pub(super) fn announce(&mut self, id: FormulaId) -> bool {
        self.announced.insert(id)
    }

    /// Records that `id` runs before a loop beside it. `false` when it did before.
    pub(super) fn let_first(&mut self, id: FormulaId) -> bool {
        self.let_first.insert(id)
    }

    pub(super) fn want(&mut self, id: FormulaId, area: CellRange) {
        let all = self.wanted.get_or_insert(id, None);
        *all = Some(all.map_or(area, |known| crate::eval::range_union(known, area)));
    }

    pub(super) fn wanted(&self, id: FormulaId) -> Option<CellRange> {
        self.wanted.get(id).copied().flatten()
    }

    /// Has the formula `id` keep its result.
    pub(super) fn close(&mut self, id: FormulaId) {
        self.closed.insert(id);
    }

    /// Ends [`Self::close`]. Whether `id` was closed.
    pub(super) fn open(&mut self, id: FormulaId) -> bool {
        *self.settled_in.get_or_insert(id, 0) = 0;
        self.closed.remove(id)
    }

    pub(in crate::eval) fn is_closed(&self, id: FormulaId) -> bool {
        self.closed.contains(id)
    }

    /// What `id` showed before the pass: `shown` when nobody asked before.
    pub(super) fn start_of(&mut self, id: FormulaId, shown: Value) -> Value {
        let start = self.starts.get_or_insert(id, None);
        start.get_or_insert(shown).clone()
    }

    /// Joins `formulas` and all loops that one of them was in. Returns the whole
    /// loop.
    pub(super) fn join(&mut self, formulas: &[FormulaId]) -> &[FormulaId] {
        let at = self.members.len();
        let mut all = Vec::with_capacity(formulas.len());
        for &id in formulas {
            match self.loop_of.get(id).copied() {
                Some(before) if before == at => {}
                Some(before) => all.append(&mut self.members[before]),
                None => {
                    all.push(id);
                    self.loop_of.get_or_insert(id, at);
                }
            }
        }
        for &id in &all {
            *self.loop_of.get_or_insert(id, at) = at;
        }
        self.members.push(all);
        &self.members[at]
    }

    /// Whether [`Self::join`] had one of `formulas` before.
    pub(super) fn are_joined(&self, formulas: &[FormulaId]) -> bool {
        formulas.iter().any(|&id| self.loop_of.get(id).is_some())
    }

    /// Records that `formulas` were settled together. One that still ran wasn't,
    /// although it is in their loop.
    pub(super) fn note_settled(&mut self, formulas: &[FormulaId]) {
        // A part of a settled loop can close once more on its own.
        let known = formulas.iter().filter_map(|&id| self.settled_in.get(id));
        let mut loop_at = known.copied().max().unwrap_or_default();
        if loop_at == 0 {
            self.settled_count += 1;
            loop_at = self.settled_count;
        }
        for &id in formulas {
            *self.settled_in.get_or_insert(id, 0) = loop_at;
        }
    }

    /// Whether `id` is in a settled loop, also as a spill that shows more than 0.
    pub(super) fn is_settled(&self, id: FormulaId) -> bool {
        self.settled_in.get(id).is_some_and(|&at| at != 0)
    }
    /// Whether both formulas were last settled together.
    pub(super) fn are_settled_together(&self, id: FormulaId, other: FormulaId) -> bool {
        let own = self.settled_in.get(id).filter(|&&at| at != 0);
        own.is_some() && own == self.settled_in.get(other)
    }

    pub(super) fn note_opened(&mut self, id: FormulaId, outside: FormulaId) {
        let pair = (id, outside);
        if self.opened.contains(&pair) {
            self.opened_again = Some(pair);
        } else {
            self.opened.push(pair);
            self.let_first = FormulaBits::default();
        }
    }

    /// A formula in a loop and the spill outside it that take turns, once.
    pub(super) const fn take_opened_again(&mut self) -> Option<(FormulaId, FormulaId)> {
        self.opened_again.take()
    }

    /// The other formulas in the loop of `id`, and those in loops that the spill
    /// `id` opened.
    pub(super) fn resting_on(&self, id: FormulaId) -> impl Iterator<Item = FormulaId> + '_ {
        let own = self.loop_of.get(id).map(|&at| self.members[at].iter());
        let opened = self
            .opened
            .iter()
            .filter(move |&&(_, outside)| outside == id);
        own.into_iter()
            .flatten()
            .copied()
            .chain(opened.map(|&(reader, _)| reader))
    }
}
