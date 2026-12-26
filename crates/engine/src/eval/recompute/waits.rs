//! Which formulas of a pass wait for which, and why the pass ends.
//!
//! A formula *waits* for a spill that changed a cell after the formula had read it,
//! and for one that took or left cells which it wants itself. From then on it runs
//! after that spill. When waits and reads close a circle, its formulas become one
//! *group*: they start once more from empty cells and without waits for each other,
//! so nothing from before can be part of what they show. A circle that closes within
//! such a group is a loop of the sheet, and what it shows is *fixed*.
//!
//! Being in a group never shows, neither in a value nor in the list of loops: a group
//! only decides which formulas start again together.
//!
//! **Why this ends.** Compare two moments of a pass by these numbers, the first that
//! differs decides:
//! 1. groups that can still be joined,
//! 2. waits between groups that aren't known yet,
//! 3. formulas of a group that aren't fixed,
//! 4. waits within a group that aren't known yet.
//!
//! Every step in [`Waits`] lowers one of them, and only those after it can rise
//! again: a group that starts again forgets what is fixed in it and its own waits.
//! Between two steps, the known waits form no circle, so each formula of the pass
//! runs at most once more. [`Waits::count_run`] checks that number.

use crate::eval::range_union;
use crate::formula_slots::{FormulaBits, FormulaId, FormulaMap};
use crate::types::{CellRange, Value};

struct Wait {
    other: FormulaId,
    /// The cells that `other` changed too late.
    area: Option<CellRange>,
    /// Whether the formula read one of them, or needs `other` for another reason. If
    /// not, it doesn't wait, and only a change of other cells has it run again.
    is_known: bool,
}

#[derive(Default)]
pub(crate) struct Waits {
    of: FormulaMap<Vec<Wait>>,
    /// The formulas that waited for each one at some time; `of` has the last word.
    waiting: FormulaMap<Vec<FormulaId>>,
    /// The spills and members of groups that had each one run again, also when it only
    /// names a cell that they changed.
    sent_by: FormulaMap<Vec<FormulaId>>,

    group_of: FormulaMap<usize>,
    groups: Vec<Vec<FormulaId>>,
    /// Formulas in a loop, whose result stays until their group starts again.
    fixed: FormulaBits,
    /// The group whose loop is being swept. Its sweeps end by the limit of iterations.
    pub(super) swept: Option<usize>,

    /// All cells that a spill in a group wanted.
    wanted: FormulaMap<Option<CellRange>>,
    /// What the formulas of loops that iterate showed before the pass.
    starts: FormulaMap<Option<Value>>,

    /// How many formulas got a result since the last step.
    runs: usize,
}

impl Waits {
    fn wait_of(&mut self, id: FormulaId, other: FormulaId) -> &mut Wait {
        let all = self.of.get_or_insert(id, Vec::new());
        let known = all.iter().position(|wait| wait.other == other);
        let at = known.unwrap_or(all.len());
        if known.is_none() {
            all.push(Wait {
                other,
                area: None,
                is_known: false,
            });
        }
        &mut all[at]
    }

    /// Has `id` run after `other` from now on. `false` when it did before.
    pub(super) fn wait_for(&mut self, id: FormulaId, other: FormulaId) -> bool {
        let is_new = !std::mem::replace(&mut self.wait_of(id, other).is_known, true);
        if is_new {
            self.waiting.get_or_insert(other, Vec::new()).push(id);
            self.runs = 0;
        }
        is_new
    }

    /// Records that `id` read cells which `others` had changed too late.
    pub(super) fn note_reads(&mut self, id: FormulaId, others: &[FormulaId]) {
        for &other in others {
            self.wait_for(id, other);
        }
    }

    /// Whether `id` has to run again, now that `other` changed cells in `area`. Not if a
    /// run after an earlier change there read none of them.
    pub(super) fn is_outdated_by(
        &mut self,
        id: FormulaId,
        other: FormulaId,
        area: CellRange,
    ) -> bool {
        let wait = self.wait_of(id, other);
        let before = wait.area;
        wait.area = Some(before.map_or(area, |all| range_union(all, area)));
        let is_known = wait.is_known;
        let is_larger = wait.area != before;
        if is_larger {
            self.runs = 0;
        }
        is_known || is_larger
    }

    /// The areas that others changed too late for `id`, each with the one that did.
    pub(super) fn late_areas(
        &self,
        id: FormulaId,
    ) -> impl Iterator<Item = (CellRange, FormulaId)> + '_ {
        let all = self.of.get(id).into_iter().flatten();
        all.filter_map(|wait| Some((wait.area?, wait.other)))
    }

    /// The formulas that `id` may have to wait for, each with whether that is known.
    pub(super) fn before(&self, id: FormulaId) -> impl Iterator<Item = (FormulaId, bool)> + '_ {
        let all = self.of.get(id).into_iter().flatten();
        all.map(|wait| (wait.other, wait.is_known))
    }

    /// The formulas that wait for `other`.
    pub(super) fn waiting_for(&self, other: FormulaId) -> impl Iterator<Item = FormulaId> + '_ {
        let all = self.waiting.get(other).into_iter().flatten().copied();
        all.filter(move |&id| self.before(id).any(|wait| wait == (other, true)))
    }

    /// Records that `cause` has `id` run again, and returns the formulas on the circle
    /// that they send each other around, if this isn't the first time.
    pub(super) fn note_sent(&mut self, id: FormulaId, cause: FormulaId) -> Vec<FormulaId> {
        let causes = self.sent_by.get_or_insert(id, Vec::new());
        if causes.contains(&cause) {
            return self.way_back(id, cause);
        }
        causes.push(cause);
        self.runs = 0;
        Vec::new()
    }

    /// The formulas from `cause` to the group of `id`, each sent by the one after it, or
    /// by another member of its group.
    fn way_back(&self, id: FormulaId, cause: FormulaId) -> Vec<FormulaId> {
        let mut seen = FormulaBits::default();
        seen.insert(cause);
        let mut found = vec![(cause, 0)];
        let mut at = 0;
        while let Some(&(sent, _)) = found.get(at) {
            if self.are_together(sent, id) {
                let before = |&place: &usize| (place != 0).then(|| found[place].1);
                let way = std::iter::successors(Some(at), before);
                return way.map(|place| found[place].0).chain([id]).collect();
            }
            let own = [sent];
            let group = self.group_of(sent).map(|group| self.members(group));
            for &member in group.unwrap_or(&own) {
                let causes = self.sent_by.get(member).into_iter().flatten();
                let new = causes.copied().filter(|&next| seen.insert(next));
                found.extend(new.map(|next| (next, at)));
            }
            at += 1;
        }
        Vec::new()
    }

    /// Whether both are one formula or in one group.
    pub(super) fn are_together(&self, id: FormulaId, other: FormulaId) -> bool {
        let group = self.group_of(id);
        id == other || (group.is_some() && group == self.group_of(other))
    }

    pub(super) const fn has_groups(&self) -> bool {
        !self.groups.is_empty()
    }

    pub(super) fn group_of(&self, id: FormulaId) -> Option<usize> {
        self.group_of.get(id).copied()
    }

    pub(super) fn members(&self, group: usize) -> &[FormulaId] {
        &self.groups[group]
    }

    /// Makes one group of `formulas` and of all groups that one of them is in. Returns
    /// it, and whether it is new.
    pub(super) fn join(&mut self, formulas: &[FormulaId]) -> (usize, bool) {
        let first = formulas.first().and_then(|&id| self.group_of(id));
        if let Some(group) = first {
            if formulas.iter().all(|&id| self.group_of(id) == Some(group)) {
                return (group, false);
            }
        }

        let group = self.groups.len();
        let mut all = Vec::with_capacity(formulas.len());
        for &id in formulas {
            match self.group_of(id) {
                Some(before) if before == group => {}
                Some(before) => {
                    let members = std::mem::take(&mut self.groups[before]);
                    self.move_to(group, &members);
                    all.extend(members);
                }
                None => {
                    self.move_to(group, &[id]);
                    all.push(id);
                }
            }
        }
        self.groups.push(all);
        self.runs = 0;
        (group, true)
    }

    fn move_to(&mut self, group: usize, members: &[FormulaId]) {
        for &id in members {
            *self.group_of.get_or_insert(id, group) = group;
        }
    }

    /// Has `group` start again: nothing in it is fixed, and nobody waits for another
    /// member.
    pub(super) fn start_again(&mut self, group: usize) {
        for &id in &self.groups[group] {
            self.fixed.remove(id);
            let all = self.of.get_or_insert(id, Vec::new());
            all.retain(|wait| self.group_of.get(wait.other) != Some(&group));
        }
    }

    /// Has the formula `id` keep its result.
    pub(super) fn fix(&mut self, id: FormulaId) {
        self.fixed.insert(id);
        self.runs = 0;
    }

    pub(super) fn unfix(&mut self, id: FormulaId) {
        self.fixed.remove(id);
    }

    pub(in crate::eval) fn is_fixed(&self, id: FormulaId) -> bool {
        self.fixed.contains(id)
    }

    /// Records that a formula got a result. Whether more of them did than `formulas`,
    /// all those of the pass, since the last step.
    pub(in crate::eval) fn count_run(&mut self, formulas: usize) -> bool {
        self.runs += usize::from(self.swept.is_none());
        self.runs > formulas
    }

    /// Records that the spill `id` wanted `area`. Whether that is more than before.
    pub(super) fn want(&mut self, id: FormulaId, area: CellRange) -> bool {
        let all = self.wanted.get_or_insert(id, None);
        let before = *all;
        *all = Some(before.map_or(area, |known| range_union(known, area)));
        *all != before
    }

    pub(super) fn wanted(&self, id: FormulaId) -> Option<CellRange> {
        self.wanted.get(id).copied().flatten()
    }

    /// What `id` showed before the pass: `shown` when nobody asked before.
    pub(super) fn start_of(&mut self, id: FormulaId, shown: Value) -> Value {
        let start = self.starts.get_or_insert(id, None);
        start.get_or_insert(shown).clone()
    }
}
