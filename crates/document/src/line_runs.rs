mod closed_groups;

pub use closed_groups::GroupedLine;
pub(crate) use closed_groups::SummaryPlace;

use std::ops::Range;

use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Axis, LineShift, Lines, Runs};

use crate::numbered_values::NumberedValues;
use crate::record::{write_list_with, Fields, Input, ObjectWriter, Record};

/// Something that rows have, or columns. Most lines have the default.
pub trait LineValue: Clone + Default + PartialEq + Record {
    const AXIS: Axis;

    /// What lines have as soon as they are inserted between two others: a group around
    /// both stays one group.
    #[must_use]
    fn between(above: &Self, below: &Self) -> Self;
}

/// What a row or a column has besides its cells.
pub trait LineSettings: LineValue {
    /// New values for some of the settings, so that two people can change
    /// different settings of a line at once. The default changes none.
    type Patch: LinePatch;

    /// Returns the patch that undoes this one.
    fn change(&mut self, patch: &Self::Patch) -> Self::Patch;

    /// The patch that sets every setting to what it is here.
    #[must_use]
    fn to_patch(&self) -> Self::Patch;

    /// What lines get that are inserted next to one with these settings.
    #[must_use]
    fn for_inserted_line(&self) -> Self;
}

pub trait LinePatch: LineValue {
    /// What is left of it beside a patch that sets some of the same settings.
    #[must_use]
    fn without_fields_of(&self, other: &Self) -> Self;
}

/// A value for each row or each column of a sheet, as runs of neighbouring lines
/// that are alike. Lines with the default are in no run.
#[derive(Clone, Debug)]
pub struct LineRuns<T> {
    /// 0 for the default.
    numbers: Runs,
    values: Values<T>,
}

/// The values that lines have.
#[derive(Clone, Debug)]
struct Values<T> {
    listed: NumberedValues<T>,
    /// With this many, those that no line has any more are dropped.
    sweep_at: usize,
}

const SWEEP_AT_LEAST: usize = 64;
const LINES_BETWEEN_MAX: u32 = 256;

/// Neighbouring lines with the same value, as JSON has them.
struct Run<T> {
    first: u32,
    last: u32,
    value: T,
}

impl<T> Default for Values<T> {
    fn default() -> Self {
        Self {
            listed: NumberedValues::default(),
            sweep_at: SWEEP_AT_LEAST,
        }
    }
}

impl<T> Values<T> {
    /// `None` for 0, the default.
    fn get(&self, number: u32) -> Option<&T> {
        self.listed.get_own(number)
    }
}

impl<T: LineValue> Values<T> {
    fn value_of(&self, number: u32) -> T {
        self.get(number).cloned().unwrap_or_default()
    }

    fn number_of(&mut self, value: T) -> u32 {
        if value == T::default() {
            0
        } else {
            self.listed.number_of(value)
        }
    }

    /// The same runs with numbers from `self`, for the converted values of `other`.
    fn numbers_for<U>(
        &mut self,
        runs: &Runs,
        other: &Values<U>,
        convert: impl Fn(&U) -> T,
    ) -> Runs {
        let mut known = FxHashMap::default();
        let mut renumbered = Runs::new();
        for (lines, number) in runs.runs() {
            let new_number = *known.entry(number).or_insert_with(|| {
                other
                    .get(number)
                    .map_or(0, |value| self.number_of(convert(value)))
            });
            renumbered.set(lines, new_number);
        }

        renumbered
    }
}

/// Patches on their way into the settings of lines.
struct Patching<'p, T: LineSettings> {
    patches: &'p LineRuns<T::Patch>,
    undo: LineRuns<T::Patch>,
    /// What came of a number and its patch before.
    known: FxHashMap<Unpatched, Patched>,
}

/// Numbers of settings and of a patch for them.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Unpatched {
    settings: u32,
    patch: u32,
}

/// Numbers of the settings after a patch and of the patch that undoes it.
#[derive(Clone, Copy)]
struct Patched {
    settings: u32,
    undo: u32,
}

impl<T: LineSettings> Patching<'_, T> {
    fn patched(&mut self, before: Unpatched, values: &mut Values<T>) -> Patched {
        let Some(patch) = self.patches.values.get(before.patch) else {
            return Patched {
                settings: before.settings,
                undo: 0,
            };
        };
        if let Some(known) = self.known.get(&before) {
            return *known;
        }

        let mut settings = values.value_of(before.settings);
        let undo = settings.change(patch);
        let patched = Patched {
            settings: values.number_of(settings),
            undo: self.undo.values.number_of(undo),
        };
        self.known.insert(before, patched);
        patched
    }
}

impl<T> Default for LineRuns<T> {
    fn default() -> Self {
        Self {
            numbers: Runs::new(),
            values: Values::default(),
        }
    }
}

impl<T: LineValue> PartialEq for LineRuns<T> {
    fn eq(&self, other: &Self) -> bool {
        self.iter().eq(other.iter())
    }
}

impl<T: LineValue + Eq> Eq for LineRuns<T> {}

const fn range(lines: Lines) -> Range<u32> {
    lines.first()..lines.last() + 1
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

    /// One value for all of these lines, in any order.
    #[must_use]
    pub fn alike(all: impl IntoIterator<Item = Lines>, value: T) -> Self {
        let mut runs = Self::default();
        let number = runs.values.number_of(value);
        for lines in all {
            runs.numbers.set(range(lines), number);
        }

        runs
    }

    fn from_runs(runs: Vec<Run<T>>) -> Option<Self> {
        let is_valid = runs.iter().all(|run| run.first <= run.last)
            && runs.is_sorted_by(|before, run| before.last < run.first)
            && runs.last().is_none_or(|run| run.last < T::AXIS.length());

        is_valid.then(|| {
            let mut all = Self::default();
            for run in runs {
                let number = all.values.number_of(run.value);
                all.numbers.set(run.first..run.last + 1, number);
            }

            all
        })
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.numbers.is_empty()
    }

    /// `None` for a line that has the default.
    #[must_use]
    pub fn get(&self, line: u32) -> Option<&T> {
        self.values.get(self.numbers.get(line))
    }

    pub fn iter(&self) -> impl Iterator<Item = (Lines, &T)> {
        self.numbers.runs().filter_map(|(lines, number)| {
            let value = self.values.get(number)?;
            Some((Lines::between(T::AXIS, lines.start, lines.end - 1)?, value))
        })
    }

    /// Those of `lines` that have a value, cut at its ends.
    pub fn iter_in(&self, lines: Lines) -> impl Iterator<Item = (Lines, &T)> {
        self.numbers
            .runs_in(range(lines))
            .filter_map(|(run, number)| {
                let value = self.values.get(number)?;
                Some((Lines::between(T::AXIS, run.start, run.end - 1)?, value))
            })
    }

    /// Those of `lines`, in the JSON of the whole list.
    #[must_use]
    pub fn json_of(&self, lines: Lines) -> String {
        let mut out = String::new();
        write_runs(&mut out, self.iter_in(lines));
        out
    }

    /// The values go with their lines, and inserted lines get the default. Returns
    /// the numbers of the lines that are gone, counted from the first of them.
    fn follow(&mut self, shift: LineShift) -> Runs {
        match shift {
            LineShift::Insert(lines) => {
                let end = T::AXIS.length();
                let pushed_off = self.numbers.take(end - lines.count()..end);
                self.numbers.insert(lines.first(), lines.count());
                pushed_off
            }
            LineShift::Remove(lines) => {
                let removed = self.numbers.take(range(lines));
                self.numbers.remove(range(lines));
                removed
            }
            LineShift::Move(moved) => {
                let (from, landing) = (range(moved.from()), range(moved.landing()));
                let taken = self.numbers.take(from.clone());
                self.numbers.remove(from);
                self.numbers.insert(landing.start, moved.landing().count());
                self.numbers.put(landing, &taken);
                Runs::new()
            }
        }
    }

    /// The number of what lines have that are inserted after the line above `end_above`
    /// and before `below`.
    fn number_between(&mut self, end_above: u32, below: u32) -> u32 {
        let own = |line: Option<u32>| line.and_then(|index| self.get(index)).cloned();
        let above = own(end_above.checked_sub(1)).unwrap_or_default();
        let next = own(Some(below)).unwrap_or_default();
        self.values.number_of(T::between(&above, &next))
    }

    /// The values where their lines are after the shift, and whether some are gone
    /// with their lines.
    pub(crate) fn after_shift(&self, shift: LineShift) -> (Self, bool) {
        let mut after = self.clone();
        let has_lost = shift.axis() == T::AXIS && !after.follow(shift).is_empty();
        if let LineShift::Insert(lines) = shift {
            if lines.axis() == T::AXIS {
                let between = after.number_between(lines.first(), lines.last() + 1);
                after.numbers.set(range(lines), between);
            }
        }
        (after, has_lost)
    }

    /// The lines with a value. Those with few others between them come as one, as a
    /// change costs everything from its first line to its last.
    fn close_together(&self) -> Vec<Range<u32>> {
        let mut all: Vec<Range<u32>> = Vec::new();
        for (lines, _) in self.numbers.runs().filter(|&(_, number)| number != 0) {
            match all.last_mut() {
                Some(before) if lines.start - before.end <= LINES_BETWEEN_MAX => {
                    before.end = lines.end;
                }
                _ => all.push(lines),
            }
        }

        all
    }

    /// Costs all runs, but only after as many new values as there were in use.
    fn drop_unused_values(&mut self) {
        if self.values.listed.count() < self.values.sweep_at {
            return;
        }

        let mut used = Values::default();
        self.numbers = used.numbers_for(&self.numbers, &self.values, T::clone);
        used.sweep_at = SWEEP_AT_LEAST.max(2 * used.listed.count());
        self.values = used;
    }
}

impl<T: LinePatch> LineRuns<T> {
    /// What is left of these patches where `others` set the same settings of the same lines.
    pub(crate) fn without_fields_of(&self, others: &Self) -> Self {
        let mut left = self.clone();
        for (lines, other) in others.iter() {
            for (both, own) in self.iter_in(lines) {
                let number = left.values.number_of(own.without_fields_of(other));
                left.numbers.set(range(both), number);
            }
        }

        left
    }
}

impl<T: LineSettings> LineRuns<T> {
    /// Returns the patches that undo these.
    pub fn change(&mut self, patches: &LineRuns<T::Patch>) -> LineRuns<T::Patch> {
        self.drop_unused_values();

        let mut patching = Patching::<T> {
            patches,
            undo: LineRuns::default(),
            known: FxHashMap::default(),
        };
        for lines in patches.close_together() {
            self.change_lines(lines, &mut patching);
        }

        patching.undo
    }

    fn change_lines(&mut self, all: Range<u32>, patching: &mut Patching<'_, T>) {
        let mut after = Runs::new();
        for (patched_lines, patch) in patching.patches.numbers.runs_in(all.clone()) {
            for (lines, settings) in self.numbers.runs_in(patched_lines) {
                let patched = patching.patched(Unpatched { settings, patch }, &mut self.values);
                after.set(
                    lines.start - all.start..lines.end - all.start,
                    patched.settings,
                );
                patching.undo.numbers.set(lines, patched.undo);
            }
        }

        self.numbers.put(all, &after);
    }

    /// Whether the patches would change nothing.
    pub(crate) fn has(&self, patches: &LineRuns<T::Patch>) -> bool {
        let changes_nothing = |number: u32, patch: &T::Patch| {
            let mut settings = self.values.value_of(number);
            settings.change(patch) == T::Patch::default()
        };
        patches.iter().all(|(lines, patch)| {
            let mut own = self.numbers.runs_in(range(lines));
            own.all(|(_, number)| changes_nothing(number, patch))
        })
    }

    /// The patches that make these settings from the default ones.
    pub(crate) fn to_patches(&self) -> LineRuns<T::Patch> {
        let mut values = Values::default();
        let numbers = values.numbers_for(&self.numbers, &self.values, T::to_patch);
        LineRuns { numbers, values }
    }

    /// The patch for inserted `lines` that are to look like the line `beside`
    /// them.
    #[must_use]
    pub fn like_line(&self, beside: u32, lines: Lines) -> LineRuns<T::Patch> {
        let mut patches = LineRuns::default();
        if let Some(settings_beside) = self.get(beside) {
            let settings = settings_beside.for_inserted_line();
            if settings != T::default() {
                let number = patches.values.number_of(settings.to_patch());
                patches.numbers.set(range(lines), number);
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

        let lost = self.follow(shift);
        let end = T::AXIS.length();
        match shift {
            LineShift::Insert(lines) => {
                let between = self.number_between(lines.first(), lines.last() + 1);
                self.numbers.set(range(lines), between);

                // The undo's removal gives the last lines the settings of the line that
                // is last then.
                let last_kept = if lines.last() == end - 1 {
                    lines.first().checked_sub(1)
                } else {
                    Some(end - 1)
                };
                let repeated = last_kept.map_or(0, |line| self.numbers.get(line));
                self.restoring(&lost, end - lines.count()..end, repeated)
            }
            LineShift::Remove(lines) => {
                self.repeat_last_line(lines.count());
                // The undo's insertion gives the lines this first.
                let between = self.number_between(lines.first(), lines.first());
                self.restoring(&lost, range(lines), between)
            }
            LineShift::Move(_) => LineRuns::default(),
        }
    }

    /// The last `count` lines of the sheet, which have the default, get what the
    /// line before them has.
    fn repeat_last_line(&mut self, count: u32) {
        let end = T::AXIS.length();
        let first_new = end - count;
        if let Some(last_kept) = first_new.checked_sub(1) {
            self.numbers
                .set(first_new..end, self.numbers.get(last_kept));
        }
    }

    /// The settings of whole lines that are cut, counted from the first of them.
    /// The lines stay, with the default ones.
    pub(crate) fn cut(&mut self, from: Lines) -> Self {
        let taken = self.numbers.take(range(from));
        let mut values = Values::default();
        let numbers = values.numbers_for(&taken, &self.values, T::clone);
        Self { numbers, values }
    }

    /// Gives `landing` the settings that were cut from this sheet or another
    /// one. Returns what an undo has to change after it has cut them back.
    pub(crate) fn paste(&mut self, cut: &Self, landing: Lines) -> LineRuns<T::Patch> {
        self.drop_unused_values();
        let overwritten = self.numbers.take(range(landing));
        let numbers = self.values.numbers_for(&cut.numbers, &cut.values, T::clone);
        self.numbers.put(range(landing), &numbers);
        self.restoring(&overwritten, range(landing), 0)
    }

    /// The patches that give `lines` the settings they had, where all of them have
    /// those of `current` by then. `taken` counts from the first of `lines`.
    fn restoring(&self, taken: &Runs, lines: Range<u32>, current: u32) -> LineRuns<T::Patch> {
        let mut patches = LineRuns::default();
        let mut known = FxHashMap::default();
        for (run, number) in taken.runs_in(0..lines.end - lines.start) {
            if number == current {
                continue;
            }

            let patch_number = *known.entry(number).or_insert_with(|| {
                let settings = self.values.value_of(number);
                patches.values.number_of(settings.to_patch())
            });
            let changed = lines.start + run.start..lines.start + run.end;
            patches.numbers.set(changed, patch_number);
        }

        patches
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
        write_runs(out, self.iter());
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
        write_run(out, self.first, self.last, &self.value);
    }
}

fn write_runs<'r, T: LineValue + 'r>(out: &mut String, runs: impl Iterator<Item = (Lines, &'r T)>) {
    write_list_with(out, runs, |(lines, value), list| {
        write_run(list, lines.first(), lines.last(), value);
    });
}

fn write_run(out: &mut String, first: u32, last: u32, value: &impl Record) {
    let mut object = ObjectWriter::open(out);
    object.field("firstIndex", &first);
    object.field("lastIndex", &last);
    object.field("settings", value);
    object.close();
}

#[cfg(test)]
mod tests;
