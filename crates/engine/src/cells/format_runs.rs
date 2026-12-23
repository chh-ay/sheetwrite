//! The formats of one column as runs: each says where it ends and which format its rows have. Rows
//! after the last run have none. A million rows with one format take eight bytes.

use std::ops::Range;

pub(super) const NONE: u32 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    end: u32,
    format: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct FormatRuns {
    /// In row order. Neighbours differ, and the last one isn't `NONE`.
    runs: Vec<Run>,
}

impl FormatRuns {
    /// The place of the run that holds `row`, or the number of runs when it's after them all.
    fn place(&self, row: u32) -> usize {
        self.runs.partition_point(|run| run.end <= row)
    }

    #[must_use]
    pub(super) fn get(&self, row: u32) -> u32 {
        self.runs.get(self.place(row)).map_or(NONE, |run| run.format)
    }

    #[must_use]
    pub(super) fn run_count(&self) -> usize {
        self.runs.len()
    }

    /// The runs that cover some of `rows`, cut to them. Rows without a format are left out.
    pub(super) fn runs_in(&self, rows: Range<u32>) -> impl Iterator<Item = (Range<u32>, u32)> + '_ {
        let mut start = rows.start;
        self.runs[self.place(rows.start)..]
            .iter()
            .map(move |run| {
                let covered = start..run.end.min(rows.end);
                start = run.end;
                (covered, run.format)
            })
            .take_while(|(covered, _)| !covered.is_empty())
            .filter(|&(_, format)| format != NONE)
    }

    pub(super) fn set(&mut self, rows: Range<u32>, format: u32) {
        if rows.is_empty() {
            return;
        }

        let first = self.place(rows.start);
        let last = self.place(rows.end);
        let start = first.checked_sub(1).map_or(0, |before| self.runs[before].end);
        let mut new = Vec::with_capacity(3);
        if start < rows.start {
            // The rows before may lie in a run or after them all.
            let before = self.runs.get(first).map_or(NONE, |run| run.format);
            new.push(Run { end: rows.start, format: before });
        }
        new.push(Run { end: rows.end, format });
        let replaced_end = if let Some(run) = self.runs.get(last) {
            new.push(*run);
            last + 1
        } else {
            last
        };
        self.replace(first..replaced_end, new);
    }

    /// Moves the rows from `at` on down. New rows have no format.
    pub(super) fn insert_rows(&mut self, at: u32, count: u32) {
        if self.runs.last().is_none_or(|run| run.end <= at) {
            return;
        }

        let first = self.place(at);
        let start = first.checked_sub(1).map_or(0, |before| self.runs[before].end);
        for run in &mut self.runs[first..] {
            run.end += count;
        }
        let split = self.runs[first];
        let mut new = Vec::with_capacity(3);
        if start < at {
            new.push(Run { end: at, format: split.format });
        }
        new.push(Run { end: at + count, format: NONE });
        new.push(split);
        self.replace(first..first + 1, new);
    }

    /// Puts `new` in place of some runs, and joins neighbours with the same format.
    fn replace(&mut self, places: Range<usize>, mut new: Vec<Run>) {
        let mut places = places;
        if let Some(before) = places.start.checked_sub(1) {
            places.start = before;
            new.insert(0, self.runs[before]);
        }
        if let Some(after) = self.runs.get(places.end) {
            new.push(*after);
            places.end += 1;
        }
        new.dedup_by(|below, above| {
            let is_same = below.format == above.format;
            if is_same {
                above.end = below.end;
            }
            is_same
        });
        self.runs.splice(places, new);
        while self.runs.last().is_some_and(|run| run.format == NONE) {
            self.runs.pop();
        }
    }
}
