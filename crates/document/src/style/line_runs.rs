use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::Lines;
use sheetwrite_base::shift::LineShift;

use crate::record::{write_list, Fields, Input, ObjectWriter, Record};

/// Something that rows have, or columns. Most lines have the default.
pub trait LineValue: Clone + Default + PartialEq + Record {
    const AXIS: Axis;
}

/// What a row or a column has besides its cells.
pub trait LineSettings: LineValue {
    /// New values for some of the settings, so that two people can change
    /// different settings of a line at once. The default changes none.
    type Patch: LineValue;

    /// Returns the patch that undoes this one.
    fn change(&mut self, patch: &Self::Patch) -> Self::Patch;

    /// The patch that sets every setting to what it is here.
    #[must_use]
    fn to_patch(&self) -> Self::Patch;

    /// What lines get that are inserted next to one with these settings.
    #[must_use]
    fn for_inserted_line(&self) -> Self;
}

/// A value for each row or each column of a sheet, as runs of neighbouring lines
/// that are alike. Lines with the default are in no run, so equal values are
/// equal runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineRuns<T>(Vec<Run<T>>);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Run<T> {
    first: u32,
    last: u32,
    value: T,
}

impl<T> Default for LineRuns<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: LineValue> LineRuns<T> {
    /// `None` when the lines aren't in ascending order, overlap or have the
    /// wrong axis.
    #[must_use]
    pub fn new(runs: impl IntoIterator<Item = (Lines, T)>) -> Option<Self> {
        let to_run = |(lines, value): (Lines, T)| {
            (lines.axis() == T::AXIS).then(|| Run {
                first: lines.first(),
                last: lines.last(),
                value,
            })
        };

        Self::from_runs(runs.into_iter().map(to_run).collect::<Option<_>>()?)
    }

    fn from_runs(runs: Vec<Run<T>>) -> Option<Self> {
        let is_valid = runs.iter().all(|run| run.first <= run.last)
            && runs.is_sorted_by(|before, run| before.last < run.first)
            && runs.last().is_none_or(|run| run.last < T::AXIS.length());

        is_valid.then(|| {
            let mut all = Self(Vec::with_capacity(runs.len()));
            for run in runs {
                all.push(run.first, run.last, run.value);
            }

            all
        })
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `None` for a line that has the default.
    #[must_use]
    pub fn get(&self, line: u32) -> Option<&T> {
        let run = self.0.get(self.first_run_ending_at_or_after(line))?;
        (run.first <= line).then_some(&run.value)
    }

    pub fn iter(&self) -> impl Iterator<Item = (Lines, &T)> {
        self.0.iter().filter_map(|run| {
            Lines::between(T::AXIS, run.first, run.last).map(|lines| (lines, &run.value))
        })
    }

    fn first_run_ending_at_or_after(&self, line: u32) -> usize {
        self.0.partition_point(|run| run.last < line)
    }

    /// The place among the runs where those from `line` on begin. A run around
    /// `line` becomes two.
    fn split_before(&mut self, line: u32) -> usize {
        let at = self.first_run_ending_at_or_after(line);
        let Some(run) = self.0.get_mut(at).filter(|run| run.first < line) else {
            return at;
        };

        let mut rest = run.clone();
        rest.first = line;
        run.last = line - 1;
        self.0.insert(at + 1, rest);
        at + 1
    }

    /// Makes the run at `at` and the one before it one, if they are alike and
    /// nothing is between them.
    fn join(&mut self, at: usize) {
        let Some([before, run]) = at.checked_sub(1).and_then(|from| self.0.get_mut(from..=at))
        else {
            return;
        };

        if before.last + 1 == run.first && before.value == run.value {
            before.last = run.last;
            self.0.remove(at);
        }
    }

    /// The lines come after all the others.
    fn push(&mut self, first: u32, last: u32, value: T) {
        if value == T::default() {
            return;
        }

        match self.0.last_mut() {
            Some(run) if run.last + 1 == first && run.value == value => run.last = last,
            _ => self.0.push(Run { first, last, value }),
        }
    }

    /// Takes the runs of `lines` out, so that these have the default.
    fn take(&mut self, lines: Lines) -> Self {
        let start = self.split_before(lines.first());
        let end = self.split_before(lines.last() + 1);
        Self(self.0.drain(start..end).collect())
    }

    /// The runs of `from` once these lines are at `landing`.
    fn moved(mut self, from: Lines, landing: Lines) -> Self {
        for run in &mut self.0 {
            run.first = run.first - from.first() + landing.first();
            run.last = run.last - from.first() + landing.first();
        }

        self
    }

    /// Puts runs back where nothing is.
    fn put(&mut self, runs: Self) {
        let Some(first) = runs.0.first().map(|run| run.first) else {
            return;
        };

        let start = self.first_run_ending_at_or_after(first);
        let end = start + runs.0.len();
        self.0.splice(start..start, runs.0);
        self.join(end);
        self.join(start);
    }

    /// Makes room for `lines`. As many lines at the end of the sheet have the
    /// default.
    fn open(&mut self, lines: Lines) {
        let start = self.split_before(lines.first());
        for run in &mut self.0[start..] {
            run.first += lines.count();
            run.last += lines.count();
        }
    }

    /// Closes the gap that `lines` leave. They have the default.
    fn close(&mut self, lines: Lines) {
        let start = self.first_run_ending_at_or_after(lines.first());
        for run in &mut self.0[start..] {
            run.first -= lines.count();
            run.last -= lines.count();
        }

        self.join(start);
    }

    /// The values go with their lines, and inserted lines get the default.
    pub(crate) fn follow(&mut self, shift: LineShift) {
        match shift {
            LineShift::Insert(lines) => {
                let end = T::AXIS.length();
                if let Some(pushed_off) = Lines::between(T::AXIS, end - lines.count(), end - 1) {
                    self.take(pushed_off);
                }

                self.open(lines);
            }
            LineShift::Remove(lines) => {
                self.take(lines);
                self.close(lines);
            }
            LineShift::Move(moved) => {
                let (from, landing) = (moved.from(), moved.landing());
                let taken = self.take(from);
                self.close(from);
                self.open(landing);
                self.put(taken.moved(from, landing));
            }
        }
    }

    /// The last `count` lines of the sheet, which have the default, get what the
    /// line before them has.
    fn repeat_last_line(&mut self, count: u32) {
        let end = T::AXIS.length();
        if let Some(run) = self.0.last_mut().filter(|run| run.last + 1 + count == end) {
            run.last = end - 1;
        }
    }
}

/// The piece of `runs` that begins at `line`: its last line, and its value if it
/// is in a run. `next` is the first run that doesn't end before `line`.
const fn piece_at<T>(next: Option<&Run<T>>, line: u32) -> (u32, Option<&T>) {
    match next {
        Some(run) if run.first <= line => (run.last, Some(&run.value)),
        Some(run) => (run.first - 1, None),
        None => (u32::MAX, None),
    }
}

impl<T: LineSettings> LineRuns<T> {
    /// Returns the patches that undo these.
    pub fn change(&mut self, patches: &LineRuns<T::Patch>) -> LineRuns<T::Patch> {
        let mut undo = LineRuns::default();
        let ([first_patch, ..], [.., last_patch]) = (&*patches.0, &*patches.0) else {
            return undo;
        };

        let (mut line, last_line) = (first_patch.first, last_patch.last);
        let start = self.split_before(line);
        let end = self.split_before(last_line + 1);
        let before: Vec<Run<T>> = self.0.drain(start..end).collect();

        let mut after = Self(Vec::with_capacity(before.len() + patches.0.len()));
        let (mut settings_runs, mut patch_runs) = (&*before, &*patches.0);
        while line <= last_line {
            let (settings_last, own_settings) = piece_at(settings_runs.first(), line);
            let (patch_last, own_patch) = piece_at(patch_runs.first(), line);
            let last = settings_last.min(patch_last).min(last_line);

            let mut settings = own_settings.cloned().unwrap_or_default();
            if let Some(patch) = own_patch {
                undo.push(line, last, settings.change(patch));
            }

            after.push(line, last, settings);
            line = last + 1;
            settings_runs = without_first_if_before(settings_runs, line);
            patch_runs = without_first_if_before(patch_runs, line);
        }

        self.put(after);
        undo
    }

    /// The patches that make these settings from the default ones.
    pub(crate) fn to_patches(&self) -> LineRuns<T::Patch> {
        let mut patches = LineRuns::default();
        for run in &self.0 {
            patches.push(run.first, run.last, run.value.to_patch());
        }

        patches
    }

    /// The patch for inserted `lines` that are to look like the line `beside`
    /// them.
    #[must_use]
    pub fn like_line(&self, beside: u32, lines: Lines) -> LineRuns<T::Patch> {
        let mut patches = LineRuns::default();
        if let Some(settings_beside) = self.get(beside) {
            let settings = settings_beside.for_inserted_line();
            if settings != T::default() {
                patches.push(lines.first(), lines.last(), settings.to_patch());
            }
        }

        patches
    }

    /// The settings go with their lines, and inserted lines get the default
    /// ones. Where a removal makes new lines appear at the end of the sheet,
    /// they are like the last line, as in Excel. Returns what an undo has to
    /// change after it has moved the lines back.
    pub fn shift(&mut self, shift: LineShift) -> LineRuns<T::Patch> {
        if shift.axis() != T::AXIS {
            return LineRuns::default();
        }

        match shift {
            LineShift::Insert(lines) => self.insert(lines),
            LineShift::Remove(lines) => {
                let removed = self.take(lines);
                self.close(lines);
                self.repeat_last_line(lines.count());
                removed.restoring_over(lines, &T::default())
            }
            LineShift::Move(_) => {
                self.follow(shift);
                LineRuns::default()
            }
        }
    }

    /// The settings of whole lines that are cut. The lines stay, with the default
    /// ones.
    pub(crate) fn cut(&mut self, from: Lines) -> Self {
        self.take(from)
    }

    /// Gives `landing` the settings that were cut `from` this sheet or another
    /// one. Returns what an undo has to change after it has cut them back.
    pub(crate) fn paste(&mut self, cut: Self, from: Lines, landing: Lines) -> LineRuns<T::Patch> {
        let overwritten = self.take(landing);
        self.put(cut.moved(from, landing));
        overwritten.restoring_over(landing, &T::default())
    }

    fn insert(&mut self, lines: Lines) -> LineRuns<T::Patch> {
        let end = T::AXIS.length();
        let Some(pushed_off) = Lines::between(T::AXIS, end - lines.count(), end - 1) else {
            return LineRuns::default();
        };

        let lost = self.take(pushed_off);
        self.open(lines);

        // The undo's removal gives the last lines the settings of the line that is
        // last then.
        let last_kept = if lines.last() == end - 1 {
            lines.first().checked_sub(1)
        } else {
            Some(end - 1)
        };
        let repeated = last_kept.and_then(|line| self.get(line).cloned());
        lost.restoring_over(pushed_off, &repeated.unwrap_or_default())
    }

    /// The patches that give `lines` the settings they have here, where all of
    /// them have `current` by then.
    fn restoring_over(&self, lines: Lines, current: &T) -> LineRuns<T::Patch> {
        let mut patches = LineRuns::default();
        let mut runs = &*self.0;
        let mut line = lines.first();
        while line <= lines.last() {
            let (run_last, own_settings) = piece_at(runs.first(), line);
            let last = run_last.min(lines.last());
            let settings = own_settings.cloned().unwrap_or_default();
            if settings != *current {
                patches.push(line, last, settings.to_patch());
            }

            line = last + 1;
            runs = without_first_if_before(runs, line);
        }

        patches
    }
}

const fn without_first_if_before<T>(runs: &[Run<T>], line: u32) -> &[Run<T>] {
    match runs {
        [run, rest @ ..] if run.last < line => rest,
        _ => runs,
    }
}

impl<T: LineValue> Record for LineRuns<T> {
    const CAN_BE_LEFT_OUT: bool = true;

    fn read(input: &mut Input<'_, '_>) -> Self {
        if input.is_null() {
            return Self::default();
        }

        let runs = input.list(usize_from_u32(T::AXIS.length()));
        input.checked(Self::from_runs(runs), Self::default)
    }

    fn write(&self, out: &mut String) {
        write_list(out, &self.0);
    }

    fn is_left_out(&self) -> bool {
        self.is_empty()
    }
}

impl<T: LineValue> Record for Run<T> {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["firstIndex", "lastIndex", "settings"]);
        Self {
            first: fields.field("firstIndex"),
            last: fields.field("lastIndex"),
            value: fields.field("settings"),
        }
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("firstIndex", &self.first);
        object.field("lastIndex", &self.last);
        object.field("settings", &self.value);
        object.close();
    }
}

#[cfg(test)]
mod tests;
