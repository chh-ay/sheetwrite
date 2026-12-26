//! The marks beside closed groups of rows or columns.
//!
//! As in Excel, a group is closed when all its lines are hidden, and the line that sums it up has
//! a mark then. The mark follows from the hidden lines, with one exception: while the line that
//! would have it is hidden too, inside a larger closed group, its mark stays as it was. It says
//! whether the inner group is still closed when the larger one opens.

use std::ops::Range;

use sheetwrite_base::{LineShift, Lines};

use super::{range, LineRuns, LineSettings, LineValue};

/// A line that can be in groups.
pub trait GroupedLine: LineSettings {
    /// How many groups are around it.
    fn depth(&self) -> u8;

    fn is_hidden(&self) -> bool;

    fn has_mark(&self) -> bool;

    /// Whether the patch can open, close, make or part groups.
    fn changes_groups(patch: &Self::Patch) -> bool;

    fn sets_mark(patch: &Self::Patch) -> bool;

    /// The same patch, and it sets the mark.
    #[must_use]
    fn with_mark(patch: Self::Patch, has_mark: bool) -> Self::Patch;
}

/// Where the line is that sums up a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SummaryPlace {
    Before,
    After,
}

struct Mark {
    line: u32,
    is_set: bool,
    /// `None` where it stays as it is.
    by_rule: Option<bool>,
}

/// The lines where a shift can part, join or change groups.
struct Seams {
    before: Vec<Range<u32>>,
    after: Vec<Range<u32>>,
}

impl Seams {
    fn of(shift: LineShift) -> Self {
        let at = |line: u32| line..line;
        let (before, after) = match shift {
            LineShift::Insert(lines) => (vec![at(lines.first())], vec![range(lines)]),
            LineShift::Remove(lines) => (vec![range(lines)], vec![at(lines.first())]),
            LineShift::Move(moved) => {
                let (from, landing) = (range(moved.from()), range(moved.landing()));
                let (start, end) = (from.start, from.end);

                if landing.start > start {
                    (vec![from, at(landing.end)], vec![at(start), landing])
                } else {
                    (vec![at(landing.start), from], vec![landing, at(end)])
                }
            }
        };

        Self { before, after }
    }
}

impl<T: GroupedLine> LineRuns<T> {
    /// [`Self::change`], and the marks follow. One that the patches name wins.
    pub(crate) fn change_with_groups(
        &mut self,
        patches: &LineRuns<T::Patch>,
        place: SummaryPlace,
    ) -> LineRuns<T::Patch> {
        let changed = patches.iter().filter(|(_, patch)| T::changes_groups(patch));
        let near: Vec<_> = changed.map(|(lines, _)| range(lines)).collect();
        let kept = self.marks_to_keep(&near, place);

        let mut undo = self.change(patches);
        self.settle_marks(&near, place, |line| {
            patches.get(line).is_some_and(T::sets_mark)
        });
        if !undo.is_empty() {
            restore_marks::<T>(&mut undo, kept);
        }

        undo
    }

    /// [`Self::shift`], and the marks follow.
    pub(crate) fn shift_with_groups(
        &mut self,
        shift: LineShift,
        place: SummaryPlace,
    ) -> LineRuns<T::Patch> {
        let seams = Seams::of(shift);
        let kept = self.marks_to_keep(&seams.before, place);

        let mut undo = self.shift(shift);
        self.settle_marks(&seams.after, place, |_| false);
        restore_marks::<T>(&mut undo, kept);
        undo
    }

    /// Cuts lines and pastes them on the same sheet, where they can land on some of
    /// themselves. The marks follow. Returns what an undo has to change after it has cut
    /// them back.
    pub(crate) fn cut_and_paste_with_groups(
        &mut self,
        from: Lines,
        landing: Lines,
        place: SummaryPlace,
    ) -> LineRuns<T::Patch> {
        let mut near = [range(from), range(landing)];
        near.sort_unstable_by_key(|lines| lines.start);
        let kept = self.marks_to_keep(&near, place);

        let taken = self.cut(from);
        let mut undo = self.paste(&taken, landing);
        self.settle_marks(&near, place, |_| false);
        restore_marks::<T>(&mut undo, kept);
        undo
    }

    /// [`Self::cut`], and the marks around the lines follow. Returns also what an undo has to
    /// change on this sheet after it has cut the lines back.
    #[expect(
        clippy::type_complexity,
        reason = "a plain pair; the limit is being raised"
    )]
    pub(crate) fn cut_with_groups(
        &mut self,
        from: Lines,
        place: SummaryPlace,
    ) -> (Self, LineRuns<T::Patch>) {
        let near = [range(from)];
        let kept = self.marks_to_keep(&near, place);

        let taken = self.cut(from);
        self.settle_marks(&near, place, |_| false);
        let mut undo = LineRuns::default();
        restore_marks::<T>(&mut undo, kept);
        (taken, undo)
    }

    /// [`Self::paste`], and the marks follow.
    pub(crate) fn paste_with_groups(
        &mut self,
        cut: &Self,
        landing: Lines,
        place: SummaryPlace,
    ) -> LineRuns<T::Patch> {
        let near = [range(landing)];
        let kept = self.marks_to_keep(&near, place);

        let mut undo = self.paste(cut, landing);
        self.settle_marks(&near, place, |_| false);
        restore_marks::<T>(&mut undo, kept);
        undo
    }

    /// The marks that the rule alone wouldn't bring back, with their lines.
    fn marks_to_keep(&self, near: &[Range<u32>], place: SummaryPlace) -> Vec<(u32, bool)> {
        self.marks_near(near, place)
            .into_iter()
            .filter(|mark| mark.by_rule != Some(mark.is_set))
            .map(|mark| (mark.line, mark.is_set))
            .collect()
    }

    fn settle_marks(
        &mut self,
        near: &[Range<u32>],
        place: SummaryPlace,
        is_given: impl Fn(u32) -> bool,
    ) {
        for mark in self.marks_near(near, place) {
            let Some(is_closed) = mark.by_rule else {
                continue;
            };
            if is_closed == mark.is_set || is_given(mark.line) {
                continue;
            }

            let mut settings = self.get(mark.line).cloned().unwrap_or_default();
            settings.change(&T::with_mark(T::Patch::default(), is_closed));
            self.set(mark.line, settings);
        }
    }

    /// The lines that have a mark or could have one, in and beside the groups around `near`,
    /// whose ranges are in order.
    fn marks_near(&self, near: &[Range<u32>], place: SummaryPlace) -> Vec<Mark> {
        let mut marks = Vec::new();
        let mut next = 0;
        for lines in near {
            if lines.end < next {
                continue;
            }

            let around = self.with_groups_around(lines.clone(), next);
            next = around.end;
            for (run, value) in self.runs_with_plain_ones(around) {
                let is_set = value.is_some_and(T::has_mark);
                let could_be = lines_to_ask(run, is_set).map(|line| Mark {
                    line,
                    is_set,
                    by_rule: self.mark_by_rule(line, place),
                });
                marks.extend(could_be.filter(|mark| is_set || mark.by_rule != Some(false)));
            }
        }

        marks
    }

    /// `lines`, the groups that they are in or touch, and a line on each side. Not before
    /// `start_min`.
    fn with_groups_around(&self, lines: Range<u32>, start_min: u32) -> Range<u32> {
        let mut start = lines.start.max(start_min);
        while start > start_min {
            let (run, value) = self.run_at(start - 1);
            if depth_of(value) == 0 {
                start -= 1;
                break;
            }
            start = run.start.max(start_min);
        }

        let length = T::AXIS.length();
        let mut end = lines.end;
        while end < length {
            let (run, value) = self.run_at(end);
            if depth_of(value) == 0 {
                end += 1;
                break;
            }
            end = run.end;
        }

        start..end
    }

    /// Whether the line has a mark by the rule. `None` where it stays as it is.
    fn mark_by_rule(&self, line: u32, place: SummaryPlace) -> Option<bool> {
        let own = self.get(line);
        let next_outwards = |run: Range<u32>| match place {
            SummaryPlace::After => run.start.checked_sub(1),
            SummaryPlace::Before => (run.end < T::AXIS.length()).then_some(run.end),
        };

        let mut at = next_outwards(line..line + 1);
        let mut has_group = false;
        while let Some(inside) = at {
            let (run, value) = self.run_at(inside);
            if depth_of(value) <= depth_of(own) {
                break;
            }
            if !value.is_some_and(T::is_hidden) {
                return Some(false);
            }

            has_group = true;
            at = next_outwards(run);
        }

        if has_group && own.is_some_and(T::is_hidden) {
            None
        } else {
            Some(has_group)
        }
    }

    /// The run with the line, and what its lines have.
    #[expect(
        clippy::type_complexity,
        reason = "a plain pair; the limit is being raised"
    )]
    fn run_at(&self, line: u32) -> (Range<u32>, Option<&T>) {
        let (run, number) = self.numbers.run_at(line);
        (
            run.start..run.end.min(T::AXIS.length()),
            self.values.get(number),
        )
    }

    #[expect(
        clippy::type_complexity,
        reason = "a plain pair; the limit is being raised"
    )]
    fn runs_with_plain_ones(
        &self,
        lines: Range<u32>,
    ) -> impl Iterator<Item = (Range<u32>, Option<&T>)> {
        self.numbers
            .runs_in(lines)
            .map(|(run, number)| (run, self.values.get(number)))
    }
}

/// A line that isn't at an end of its run has a neighbour with the same depth on both sides,
/// so it can't sum up a group.
fn lines_to_ask(run: Range<u32>, has_mark: bool) -> impl Iterator<Item = u32> {
    let last = run.end - 1;
    let (start, rest) = if has_mark {
        (run, None)
    } else {
        let has_another_end = last > run.start;
        (run.start..run.start + 1, has_another_end.then_some(last))
    };

    start.chain(rest)
}

fn depth_of<T: GroupedLine>(line: Option<&T>) -> u8 {
    line.map_or(0, T::depth)
}

/// Marks that the undo sets already stay as it sets them.
fn restore_marks<T: GroupedLine>(undo: &mut LineRuns<T::Patch>, marks: Vec<(u32, bool)>) {
    for (line, has_mark) in marks {
        let patch = undo.get(line).cloned().unwrap_or_default();
        if !T::sets_mark(&patch) {
            undo.set(line, T::with_mark(patch, has_mark));
        }
    }
}

impl<T: LineValue> LineRuns<T> {
    fn set(&mut self, line: u32, value: T) {
        let number = self.values.number_of(value);
        self.numbers.set(line..line + 1, number);
    }
}

#[cfg(test)]
mod tests;
