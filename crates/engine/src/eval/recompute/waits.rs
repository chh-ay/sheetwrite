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
//! Another member of the group can still change what a fixed formula read. Then its
//! loop runs again, and formulas that do this to each other in turns are one loop.
//!
//! **Why this ends.** First, what can happen to the groups:
//! 1. Groups are *joined*. That leaves fewer, and nothing takes a group apart.
//! 2. A wait between two groups becomes known, or that one sends the other back, or
//!    does so with more cells. That is *recorded*, and only 1 forgets it.
//!
//! While neither happens, the groups form no circle: a change that comes back to its
//! group on a recorded way joins all groups on it. So changes only go on to later
//! groups, and a group starts again only after one before it changed.
//!
//! Second, what can happen in a group from one start to the next:
//! 3. A loop *opens* for a member that never opened it, or is joined with the loop of
//!    that member. Nothing takes a loop apart.
//! 4. A formula is *fixed*. Only 3 changes that.
//! 5. A wait in the group becomes known. Nothing forgets it.
//!
//! Between two of these steps, the known waits form no circle, so each formula of the pass
//! gets a result at most once more. Until one does, each can be tried on a guess once.
//! [`Waits::count_run`] checks that number. If a mistake here made it wrong, the pass
//! would still end: from then on nothing runs again, no loop is swept, and what rests on
//! an old value shows a loop.

use crate::eval::range_union;
use crate::formula_slots::{FormulaBits, FormulaId, FormulaMap};
use crate::types::{CellRange, Value};

/// So many times the runs that the proof allows, a pass goes on.
const PATIENCE: usize = 10;

struct Wait {
    other: FormulaId,
    /// The cells that `other` changed too late.
    area: Option<CellRange>,
    /// Whether the formula read one of them, or needs `other` for another reason. If
    /// not, it doesn't wait, and only a change of other cells has it run again.
    is_known: bool,
    /// Whether it was forgotten once. If it comes back, it stays.
    was_forgotten: bool,
}

/// Sets of formulas that only grow. Each formula is in one at most.
#[derive(Default)]
struct Groups {
    of: FormulaMap<Option<usize>>,
    members: Vec<Vec<FormulaId>>,
}

impl Groups {
    fn get(&self, id: FormulaId) -> Option<usize> {
        self.of.get(id).copied().flatten()
    }

    /// Whether both are one formula or in one group.
    fn are_together(&self, id: FormulaId, other: FormulaId) -> bool {
        let group = self.get(id);
        id == other || (group.is_some() && group == self.get(other))
    }

    /// Makes one group of `formulas` and of all groups that one of them is in. Returns
    /// it, and whether it is new.
    fn join(&mut self, formulas: &[FormulaId]) -> (usize, bool) {
        let first = formulas.first().and_then(|&id| self.get(id));
        if let Some(group) = first {
            if formulas.iter().all(|&id| self.get(id) == Some(group)) {
                return (group, false);
            }
        }

        let group = self.members.len();
        let mut all = Vec::with_capacity(formulas.len());
        for &id in formulas {
            let before = self.get(id);
            if before == Some(group) {
                continue;
            }
            let joining = before.map_or_else(
                || vec![id],
                |known| std::mem::take(&mut self.members[known]),
            );
            for &member in &joining {
                *self.of.get_or_insert(member, None) = Some(group);
            }
            all.extend(joining);
        }
        self.members.push(all);
        (group, true)
    }
}

#[derive(Default)]
pub(crate) struct Waits {
    of: FormulaMap<Vec<Wait>>,
    /// The formulas that waited for each one at some time; `of` has the last word.
    waiting: FormulaMap<Vec<FormulaId>>,
    /// The spills and members of groups that had each one run again, also when it only
    /// names a cell that they changed.
    sent_by: FormulaMap<Vec<FormulaId>>,

    groups: Groups,
    /// Whether a loop ended that a formula is in which runs as a spill.
    pub(super) has_spill_loop: bool,
    /// Loops within the groups that are swept as one.
    loops: Groups,
    /// Formulas in a loop, whose result stays until their group starts again.
    fixed: FormulaBits,
    /// The group whose loop is being swept. Its sweeps end by the limit of iterations.
    pub(in crate::eval) swept: Option<usize>,

    /// All cells that a spill in a group wanted.
    wanted: FormulaMap<Option<CellRange>>,
    /// The cells that each spill wanted in its latest run.
    latest: FormulaMap<Option<CellRange>>,
    /// What the formulas of loops that iterate showed before the pass.
    starts: FormulaMap<Option<Value>>,

    /// How many formulas got a result since the last step.
    runs: usize,
    /// Whether nothing runs again in this pass.
    pub(super) has_given_up: bool,
}

impl Waits {
    /// New ones, which only know what loops showed before the pass.
    pub(super) fn start_again_all(self) -> Self {
        Self {
            starts: self.starts,
            ..Self::default()
        }
    }

    fn wait_of(&mut self, id: FormulaId, other: FormulaId) -> &mut Wait {
        let all = self.of.get_or_insert(id, Vec::new());
        let known = all.iter().position(|wait| wait.other == other);
        let at = known.unwrap_or(all.len());
        if known.is_none() {
            all.push(Wait {
                other,
                area: None,
                is_known: false,
                was_forgotten: false,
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

    /// Whether `id` waits for `other` and that can still be forgotten.
    pub(super) fn can_forget(&self, id: FormulaId, other: FormulaId) -> bool {
        let mut all = self.of.get(id).into_iter().flatten();
        all.any(|wait| wait.other == other && wait.is_known && !wait.was_forgotten)
    }

    /// Has `id` no longer wait for `other`, whose latest size doesn't reach what `id`
    /// reads or wants.
    pub(super) fn forget(&mut self, id: FormulaId, other: FormulaId) {
        let wait = self.wait_of(id, other);
        wait.area = None;
        wait.is_known = false;
        wait.was_forgotten = true;
        self.runs = 0;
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
        if self.add_cause(id, cause) {
            Vec::new()
        } else {
            self.way_back(id, cause)
        }
    }

    /// Records that `cause` has `id` run again. `false` when it did before.
    pub(super) fn add_cause(&mut self, id: FormulaId, cause: FormulaId) -> bool {
        let causes = self.sent_by.get_or_insert(id, Vec::new());
        let is_new = !causes.contains(&cause);
        if is_new {
            causes.push(cause);
            self.runs = 0;
        }
        is_new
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
                seen.insert(member);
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
        self.groups.are_together(id, other)
    }

    pub(super) const fn has_groups(&self) -> bool {
        !self.groups.members.is_empty()
    }

    pub(super) fn group_of(&self, id: FormulaId) -> Option<usize> {
        self.groups.get(id)
    }

    pub(super) fn members(&self, group: usize) -> &[FormulaId] {
        &self.groups.members[group]
    }

    /// Makes one group of `formulas` and of all groups that one of them is in. Returns
    /// it, and whether it is new.
    pub(super) fn join(&mut self, formulas: &[FormulaId]) -> (usize, bool) {
        let (group, is_new) = self.groups.join(formulas);
        if is_new {
            self.runs = 0;
        }
        (group, is_new)
    }

    /// The loop that `formulas` form with those that one of them was in before.
    pub(super) fn join_loops(&mut self, formulas: &[FormulaId]) -> &[FormulaId] {
        let (at, _) = self.loops.join(formulas);
        &self.loops.members[at]
    }

    /// Opens the loop of the fixed formula `id`, because the member `cause` of its group
    /// changed what `id` read. The second time, both are one loop.
    /// Returns its formulas, or none if it is one already.
    pub(super) fn open_loop(&mut self, id: FormulaId, cause: FormulaId) -> Vec<FormulaId> {
        if self.loops.are_together(id, cause) {
            return Vec::new();
        }
        let joining = if self.add_cause(id, cause) {
            vec![id]
        } else {
            vec![id, cause]
        };
        let formulas = self.join_loops(&joining).to_vec();
        for &member in &formulas {
            self.fixed.remove(member);
        }
        self.runs = 0;
        formulas
    }

    /// Has `group` start again: nothing in it is fixed, and nothing known about how its
    /// members rest on each other.
    pub(super) fn start_again(&mut self, group: usize) {
        for &id in &self.groups.members[group] {
            self.fixed.remove(id);
            *self.loops.of.get_or_insert(id, None) = None;
            let is_outside = |other: FormulaId| self.groups.get(other) != Some(group);
            let waits = self.of.get_or_insert(id, Vec::new());
            waits.retain(|wait| is_outside(wait.other));
            let causes = self.sent_by.get_or_insert(id, Vec::new());
            causes.retain(|&cause| is_outside(cause));
        }
    }

    /// Has the formula `id` keep its result.
    pub(super) fn fix(&mut self, id: FormulaId) {
        self.fixed.insert(id);
    }

    /// Makes one group of `formulas`, whose loop is swept from now on. Returns the group
    /// that was swept before.
    pub(in crate::eval) fn sweep_group_of(&mut self, formulas: &[FormulaId]) -> Option<usize> {
        let (group, _) = self.join(formulas);
        self.swept.replace(group)
    }

    /// Records that a loop has ended with the values that it shows.
    pub(super) const fn note_ended_loop(&mut self) {
        self.runs = 0;
    }

    /// Records that a sweep was void, so its loop is found again.
    pub(super) const fn count_void_sweep(&mut self) {
        self.runs += 1;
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
        self.has_given_up |= self.runs > formulas.saturating_mul(PATIENCE);
        #[cfg(test)]
        if crate::eval::LOOP_TRIAL.get() == crate::eval::LoopTrial::GivesUp {
            self.has_given_up |= self.has_groups();
            return false;
        }
        self.runs > formulas
    }

    /// Records that the spill `id` wanted `area`. Whether that is more than before.
    pub(super) fn want(&mut self, id: FormulaId, area: CellRange) -> bool {
        let all = self.wanted.get_or_insert(id, None);
        let before = *all;
        *all = Some(before.map_or(area, |known| range_union(known, area)));
        *all != before
    }

    /// Takes back what [`Self::want`] recorded, for a size that isn't final.
    pub(super) fn set_wanted(&mut self, id: FormulaId, before: Option<CellRange>) {
        *self.wanted.get_or_insert(id, None) = before;
    }

    pub(super) fn wanted(&self, id: FormulaId) -> Option<CellRange> {
        self.wanted.get(id).copied().flatten()
    }

    /// Records the cells that the latest run of the spill `id` wanted.
    pub(super) fn set_latest(&mut self, id: FormulaId, area: CellRange) {
        *self.latest.get_or_insert(id, None) = Some(area);
    }

    /// The cells through which the spill `id` can close a circle: those of its latest
    /// run, or of a guess if it has not run.
    pub(super) fn counting(&self, id: FormulaId) -> Option<CellRange> {
        let latest = self.latest.get(id).copied().flatten();
        latest.or_else(|| self.wanted(id))
    }

    /// What `id` showed before the pass: `shown` when nobody asked before.
    pub(super) fn start_of(&mut self, id: FormulaId, shown: Value) -> Value {
        let start = self.starts.get_or_insert(id, None);
        start.get_or_insert(shown).clone()
    }
}
