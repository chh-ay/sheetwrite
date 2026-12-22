//! What a person can undo and redo in this document.
//!
//! [`UndoSteps::take`] gives the step to apply, and [`UndoSteps::finish`] says
//! how that went. Between the two, the step already counts as undone or redone,
//! so that a listener sees the lists as they are after the change.

mod bytes;
pub(crate) mod kept_cells;

use std::rc::Rc;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::{Area, LineShift};

use crate::ids::SheetId;
use crate::sheet_area::SheetArea;
use kept_cells::KeptCells;

/// The person's own action, held outside of this crate under this number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActionId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StepId(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Undo,
    Redo,
}

/// One part of a step. The parts of a step apply in their order.
#[derive(Clone, Debug)]
pub enum StepPart {
    /// Only writes cells.
    Cells(KeptCells),
    Elsewhere {
        action: ActionId,
        byte_length: usize,
    },
}

/// Where a part is: the `index`th of those that undo or redo the step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartPlace {
    pub step: StepId,
    pub direction: Direction,
    pub index: usize,
}

/// Rows or columns that someone else edited, as they are where a part applies.
#[derive(Clone, Debug)]
pub struct OthersLines {
    pub sheet: SheetId,
    /// The name that formulas use for the sheet there.
    pub sheet_name: Rc<str>,
    /// In the order in which they were made.
    pub edits: Vec<LineShift>,
}

/// What a person did, as [`UndoSteps::push`] takes it.
#[derive(Clone, Debug)]
pub struct NewStep {
    /// Such as "Paste", for the status bar.
    pub name: Rc<str>,
    pub undo: Vec<StepPart>,
    pub redo: Vec<StepPart>,
    /// It puts cells in other places, so the steps before it fit only once it is
    /// undone.
    pub moves_cells: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct StepLimits {
    pub steps_max: usize,
    /// Of all steps that can be undone. The newest one stays even when it is larger.
    pub bytes_max: usize,
}

impl Default for StepLimits {
    fn default() -> Self {
        Self {
            steps_max: 200,
            bytes_max: 256 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextTry {
    /// Such as when rows must load first.
    CanWork,
    /// A second refusal for the same reason means that it never works.
    MayWork,
    /// Such as when the step is too large.
    NeverWorks,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub reason: String,
    pub next_try: NextTry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterRefusal {
    Kept,
    GivenUp {
        /// They would write to the wrong cells.
        with_steps_before: bool,
    },
}

/// How a taken step went.
#[derive(Clone, Debug)]
pub enum Outcome {
    Applied {
        /// The parts that applied, when some of the step was left out for good.
        done: Option<Vec<StepPart>>,
        /// What leads back, when others wrote since the step was made.
        way_back: Option<Vec<StepPart>>,
    },
    Refused(Refusal),
    /// Nothing says why. The step stays as it was.
    Failed,
}

#[derive(Debug)]
enum StepState {
    CanApply {
        /// Why its last undo was refused.
        refusal: Option<String>,
    },
    /// Someone else moved the cells that it moved, so nothing can apply it.
    GivenUp,
}

/// Where others wrote, by sheet. Someone may write the same cells for hours, so
/// each area is in it once.
pub type OthersCells = FxHashMap<SheetId, FxHashSet<Area>>;

#[derive(Debug)]
struct Step {
    id: StepId,
    work: NewStep,
    state: StepState,
    /// Someone else took cells or lines from it.
    is_shortened: bool,
    /// On the sheets that the step applies to next.
    others_cells: OthersCells,
    /// Someone else edited the document since the step was made, so what it holds
    /// may not lead back to the same document.
    is_others_after: bool,
}

#[derive(Debug)]
enum Phase {
    /// An edit that belongs to the same action can still join the newest step.
    Open,
    Closed,
    Applying(Direction),
}

/// The step that undo or redo applies now.
#[derive(Clone, Debug)]
pub enum TakenStep<'s> {
    Parts {
        id: StepId,
        name: &'s str,
        parts: &'s [StepPart],
        is_shortened: bool,
        /// Undo and redo leave these alone.
        others_cells: &'s OthersCells,
        /// [`Outcome::Applied`] needs the way back then.
        is_others_after: bool,
    },
    /// It is gone now, and so are the ones behind it.
    GivenUp { name: Rc<str> },
}

/// A step in the list, for an edit of someone else that goes past it.
#[derive(Clone, Copy, Debug)]
pub struct ListedStep<'s> {
    pub id: StepId,
    /// What applies to the sheet next.
    pub next: &'s [StepPart],
    /// What applies after that, the other way.
    pub back: &'s [StepPart],
    pub has_others_cells: bool,
}

#[derive(Debug)]
pub struct UndoSteps {
    limits: StepLimits,
    /// The newest is last, in both lists.
    done: Vec<Step>,
    undone: Vec<Step>,
    phase: Phase,
    next_id: u32,
    dropped: Vec<ActionId>,
}

impl StepId {
    #[must_use]
    pub const fn from_number(number: u32) -> Self {
        Self(number)
    }

    #[must_use]
    pub const fn number(self) -> u32 {
        self.0
    }
}

impl StepPart {
    #[must_use]
    pub fn byte_length(&self) -> usize {
        match self {
            Self::Cells(cells) => cells.byte_length(),
            Self::Elsewhere { byte_length, .. } => *byte_length,
        }
    }

    const fn action(&self) -> Option<ActionId> {
        match self {
            Self::Cells(_) => None,
            Self::Elsewhere { action, .. } => Some(*action),
        }
    }
}

impl Step {
    fn byte_length(&self) -> usize {
        let parts = self.work.undo.iter().chain(&self.work.redo);
        parts.map(StepPart::byte_length).sum()
    }

    fn parts(&self, direction: Direction) -> &[StepPart] {
        match direction {
            Direction::Undo => &self.work.undo,
            Direction::Redo => &self.work.redo,
        }
    }

    const fn parts_mut(&mut self, direction: Direction) -> &mut Vec<StepPart> {
        match direction {
            Direction::Undo => &mut self.work.undo,
            Direction::Redo => &mut self.work.redo,
        }
    }
}

impl UndoSteps {
    #[must_use]
    pub const fn new(limits: StepLimits) -> Self {
        Self {
            limits,
            done: Vec::new(),
            undone: Vec::new(),
            phase: Phase::Closed,
            // JavaScript takes 0 for "none".
            next_id: 1,
            dropped: Vec::new(),
        }
    }

    /// Adds what a person just did. With `joins`, from [`Self::open_step`] right
    /// after the edit before, one undo takes both back. Too late for that, it
    /// becomes a step of its own.
    pub fn push(&mut self, new: NewStep, joins: Option<StepId>) {
        if new.undo.is_empty() {
            self.drop_parts(new.redo);
            return;
        }

        if joins.is_some() && joins == self.open_step() {
            self.join(new);
        } else {
            self.add(new);
        }

        self.drop_oldest();
    }

    fn join(&mut self, new: NewStep) {
        let Some(newest) = self.done.last_mut() else {
            return;
        };

        // The later edit is undone first.
        newest.work.undo.splice(0..0, new.undo);
        newest.work.redo.extend(new.redo);
        newest.work.moves_cells |= new.moves_cells;
    }

    fn add(&mut self, new: NewStep) {
        for stale in std::mem::take(&mut self.undone) {
            self.drop_step(stale);
        }

        let id = StepId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        self.phase = Phase::Open;

        self.done.push(Step {
            id,
            work: new,
            state: StepState::CanApply { refusal: None },
            is_shortened: false,
            others_cells: FxHashMap::default(),
            is_others_after: false,
        });
    }

    fn drop_oldest(&mut self) {
        let mut bytes: usize = self.done.iter().map(Step::byte_length).sum();
        let mut count = 0;

        for step in &self.done {
            let left = self.done.len() - count;
            let is_over = left > self.limits.steps_max || bytes > self.limits.bytes_max;
            if left <= 1 || !is_over {
                break;
            }

            bytes -= step.byte_length();
            count += 1;
        }

        let oldest: Vec<_> = self.done.drain(..count).collect();
        for step in oldest {
            self.drop_step(step);
        }
    }

    /// The step that the next edit can still join.
    #[must_use]
    pub fn open_step(&self) -> Option<StepId> {
        match self.phase {
            Phase::Open => self.next(Direction::Undo),
            Phase::Closed | Phase::Applying(_) => None,
        }
    }

    /// Someone else's edit applied: the next edit starts a step of its own.
    pub const fn close_step(&mut self) {
        if matches!(self.phase, Phase::Open) {
            self.phase = Phase::Closed;
        }
    }

    /// The step to apply now. [`Self::finish`] must follow, except after
    /// [`TakenStep::GivenUp`].
    pub fn take(&mut self, direction: Direction) -> Option<TakenStep<'_>> {
        if matches!(self.phase, Phase::Applying(_)) {
            return None;
        }

        let step = self.list_mut(direction).pop()?;
        self.phase = Phase::Closed;
        if matches!(step.state, StepState::GivenUp) {
            let name = Rc::clone(&step.work.name);
            self.drop_step(step);
            return Some(TakenStep::GivenUp { name });
        }

        self.phase = Phase::Applying(direction);
        let opposite = self.list_mut(direction.reversed());
        opposite.push(step);

        opposite.last().map(|taken| TakenStep::Parts {
            id: taken.id,
            name: &taken.work.name,
            parts: taken.parts(direction),
            is_shortened: taken.is_shortened,
            others_cells: &taken.others_cells,
            is_others_after: taken.is_others_after,
        })
    }

    /// What [`Self::finish`] does after this refusal, for the message that goes
    /// with it. A redo always stays: nothing waits behind it that must be undone.
    #[must_use]
    pub fn after_refusal(&self, refusal: &Refusal) -> AfterRefusal {
        let Phase::Applying(Direction::Undo) = self.phase else {
            return AfterRefusal::Kept;
        };
        let Some(step) = self.undone.last() else {
            return AfterRefusal::Kept;
        };

        let was_refused_so = matches!(
            &step.state,
            StepState::CanApply { refusal: Some(reason) } if *reason == refusal.reason
        );
        let is_over = match refusal.next_try {
            NextTry::CanWork => false,
            NextTry::MayWork => was_refused_so,
            NextTry::NeverWorks => true,
        };
        if !is_over {
            return AfterRefusal::Kept;
        }

        AfterRefusal::GivenUp {
            with_steps_before: step.work.moves_cells,
        }
    }

    /// Says how the taken step went.
    pub fn finish(&mut self, outcome: Outcome) {
        let Phase::Applying(direction) = self.phase else {
            return;
        };

        match outcome {
            Outcome::Applied { done, way_back } => {
                self.keep_applied(direction, done, way_back);
            }
            Outcome::Refused(refusal) => match self.after_refusal(&refusal) {
                AfterRefusal::Kept => self.put_back(direction, Some(refusal.reason)),
                AfterRefusal::GivenUp { with_steps_before } => self.give_up(with_steps_before),
            },
            Outcome::Failed => self.put_back(direction, None),
        }

        self.phase = Phase::Closed;
        self.drop_oldest();
    }

    fn keep_applied(
        &mut self,
        direction: Direction,
        done: Option<Vec<StepPart>>,
        way_back: Option<Vec<StepPart>>,
    ) {
        let Some(mut step) = self.list_mut(direction.reversed()).pop() else {
            return;
        };

        // It counts for this time only: later it may be refused anew.
        step.state = StepState::CanApply { refusal: None };
        let is_empty = done.as_ref().is_some_and(Vec::is_empty);
        let new_way_back = if is_empty { Some(Vec::new()) } else { way_back };
        if new_way_back.is_some() {
            step.others_cells = FxHashMap::default();
            step.is_others_after = false;
        }

        let (applied, back) = match direction {
            Direction::Undo => (&mut step.work.undo, &mut step.work.redo),
            Direction::Redo => (&mut step.work.redo, &mut step.work.undo),
        };
        let replaced = [
            done.map(|parts| std::mem::replace(applied, parts)),
            new_way_back.map(|parts| std::mem::replace(back, parts)),
        ];

        // What is left of a part can keep its action.
        let is_kept = |action: ActionId| {
            let mut parts = step.work.undo.iter().chain(&step.work.redo);
            parts.any(|part| part.action() == Some(action))
        };
        let is_gone = |part: &StepPart| !part.action().is_some_and(is_kept);
        let old_parts = replaced.into_iter().flatten().flatten();
        self.drop_parts(old_parts.filter(is_gone).collect());

        self.list_mut(direction.reversed()).push(step);
    }

    fn put_back(&mut self, direction: Direction, reason: Option<String>) {
        let Some(mut step) = self.list_mut(direction.reversed()).pop() else {
            return;
        };

        if direction == Direction::Undo && reason.is_some() {
            step.state = StepState::CanApply { refusal: reason };
        }
        self.list_mut(direction).push(step);
    }

    fn give_up(&mut self, with_steps_before: bool) {
        let refused = self.undone.pop();
        let before = if with_steps_before {
            std::mem::take(&mut self.done)
        } else {
            Vec::new()
        };

        for step in refused.into_iter().chain(before) {
            self.drop_step(step);
        }
    }

    /// Someone else moved what the step moved. It stays as one that says so, and
    /// the ones behind it go: they would write to the wrong cells.
    pub fn give_up_from(&mut self, id: StepId) {
        for direction in [Direction::Undo, Direction::Redo] {
            let list = self.list_mut(direction);
            let Some(index) = list.iter().position(|step| step.id == id) else {
                continue;
            };

            let behind: Vec<_> = list.drain(..index).collect();
            let step = list.first_mut();
            let own_parts = step.map(|given_up| {
                given_up.state = StepState::GivenUp;
                let undo = std::mem::take(&mut given_up.work.undo);
                (undo, std::mem::take(&mut given_up.work.redo))
            });

            for step in behind {
                self.drop_step(step);
            }
            if let Some((undo, redo)) = own_parts {
                self.drop_parts(undo);
                self.drop_parts(redo);
            }
        }
    }

    /// The steps of that list, the newest first: the way that an edit of someone
    /// else goes back through them.
    pub fn from_newest(&self, direction: Direction) -> impl Iterator<Item = ListedStep<'_>> {
        let steps = self.list(direction).iter().rev();
        steps.map(move |step| ListedStep {
            id: step.id,
            next: step.parts(direction),
            back: step.parts(direction.reversed()),
            has_others_cells: !step.others_cells.is_empty(),
        })
    }

    /// Someone else's edit applied, whatever it was.
    pub fn others_edited(&mut self) {
        self.close_step();
        for step in self.done.iter_mut().chain(&mut self.undone) {
            step.is_others_after = true;
        }
    }

    /// Moves the cells of a part, and the references in its formulas.
    pub fn follow_lines(&mut self, place: PartPlace, lines: &OthersLines) {
        if let Some(cells) = self.kept_cells(place) {
            for &edit in &lines.edits {
                cells.follow_lines(&lines.sheet, &lines.sheet_name, edit);
            }
        }
    }

    /// Writes the name that someone else gave a sheet into the formulas of a part.
    pub fn follow_new_name(&mut self, place: PartPlace, from: &Rc<str>, to: &Rc<str>) {
        if let Some(cells) = self.kept_cells(place) {
            cells.follow_new_name(from, to);
        }
    }

    fn kept_cells(&mut self, place: PartPlace) -> Option<&mut KeptCells> {
        let step = self.step_mut(place.step)?;
        match step.parts_mut(place.direction).get_mut(place.index)? {
            StepPart::Cells(cells) => Some(cells),
            StepPart::Elsewhere { .. } => None,
        }
    }

    /// Someone else wrote in these cells, given as they are where the step
    /// applies next.
    pub fn others_wrote(&mut self, id: StepId, areas: impl IntoIterator<Item = SheetArea>) {
        if let Some(step) = self.step_mut(id) {
            for SheetArea { sheet_id, area } in areas {
                step.others_cells.entry(sheet_id).or_default().insert(area);
            }
        }
    }

    /// Moves the cells that others wrote, as [`Self::others_wrote`] got them.
    pub fn move_others_cells(&mut self, id: StepId, lines: &OthersLines) {
        let step = self.step_mut(id);
        let Some(areas) = step.and_then(|own| own.others_cells.get_mut(&lines.sheet)) else {
            return;
        };

        for edit in &lines.edits {
            let parts = areas.iter().flat_map(|area| edit.split(*area));
            *areas = parts.map(|(_, after)| after).collect();
        }
    }

    /// Removes what someone else's edit left empty: parts without cells, and the
    /// actions in `emptied`. A step that can't be undone and redone any more does
    /// nothing. It stays, so that undoing it doesn't undo the one before it.
    pub fn remove_emptied(&mut self, id: StepId, emptied: &[ActionId]) {
        let Some(step) = self.step_mut(id) else {
            return;
        };

        let mut removed = Vec::new();
        for direction in [Direction::Undo, Direction::Redo] {
            let parts = step.parts_mut(direction);
            removed.extend(parts.extract_if(.., |part| match part {
                StepPart::Cells(cells) => cells.pieces().is_empty(),
                StepPart::Elsewhere { action, .. } => emptied.contains(action),
            }));
        }

        if step.work.undo.is_empty() || step.work.redo.is_empty() {
            removed.append(&mut step.work.undo);
            removed.append(&mut step.work.redo);
        }

        self.drop_parts(removed);
    }

    /// Someone else took something from the step, which undo then says.
    pub fn mark_shortened(&mut self, id: StepId) {
        if let Some(step) = self.step_mut(id) {
            step.is_shortened = true;
        }
    }

    fn step(&self, id: StepId) -> Option<&Step> {
        let mut steps = self.done.iter().chain(&self.undone);
        steps.find(|step| step.id == id)
    }

    fn step_mut(&mut self, id: StepId) -> Option<&mut Step> {
        let mut steps = self.done.iter_mut().chain(&mut self.undone);
        steps.find(|step| step.id == id)
    }

    /// Forgets the step that was undone last, so that nothing can redo it.
    pub fn forget_undone(&mut self, id: StepId) {
        if self.undone.last().is_some_and(|step| step.id == id) {
            if let Some(step) = self.undone.pop() {
                self.drop_step(step);
            }
        }
    }

    pub fn clear(&mut self) {
        let done = std::mem::take(&mut self.done);
        let undone = std::mem::take(&mut self.undone);
        for step in done.into_iter().chain(undone) {
            self.drop_step(step);
        }

        self.phase = Phase::Closed;
    }

    /// The newest step of that list: the one [`Self::take`] gives next.
    #[must_use]
    pub fn next(&self, direction: Direction) -> Option<StepId> {
        self.list(direction).last().map(|step| step.id)
    }

    /// The actions that no step needs any more. Each is given once.
    pub fn take_dropped(&mut self) -> Vec<ActionId> {
        std::mem::take(&mut self.dropped)
    }

    const fn list(&self, direction: Direction) -> &Vec<Step> {
        match direction {
            Direction::Undo => &self.done,
            Direction::Redo => &self.undone,
        }
    }

    const fn list_mut(&mut self, direction: Direction) -> &mut Vec<Step> {
        match direction {
            Direction::Undo => &mut self.done,
            Direction::Redo => &mut self.undone,
        }
    }

    fn drop_step(&mut self, step: Step) {
        self.drop_parts(step.work.undo);
        self.drop_parts(step.work.redo);
    }

    fn drop_parts(&mut self, parts: Vec<StepPart>) {
        self.dropped
            .extend(parts.into_iter().filter_map(|part| match part {
                StepPart::Elsewhere { action, .. } => Some(action),
                StepPart::Cells(_) => None,
            }));
    }

    /// Where others wrote on the sheets that the step applies to next.
    #[must_use]
    pub fn others_cells(&self, id: StepId) -> Option<&OthersCells> {
        self.step(id).map(|step| &step.others_cells)
    }
}

impl Direction {
    #[must_use]
    pub const fn reversed(self) -> Self {
        match self {
            Self::Undo => Self::Redo,
            Self::Redo => Self::Undo,
        }
    }
}

#[cfg(test)]
mod tests;
