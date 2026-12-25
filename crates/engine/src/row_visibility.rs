//! The rows of one sheet that its view hides, for SUBTOTAL and AGGREGATE.
//!
//! Excel keeps two kinds of hidden row apart. Every SUBTOTAL code skips a row
//! that a filter hides; codes 101 to 111 also skip a row that the user hid or
//! that a collapsed group hides. The AGGREGATE options that ignore hidden rows
//! skip both kinds. Each kind is a sorted list of disjoint, non-adjacent
//! inclusive row runs, so the cost follows the number of hidden ranges, not
//! the number of rows. A sheet without hidden rows holds one null pointer.

use crate::memory::{StoreMemoryStats, SHEET_INDEXES_METADATA};
use crate::transfer::Writer;
use crate::transfer::{Reader, TransferResult};

/// Inclusive data rows `start..=end`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct RowRun {
    start: u32,
    end: u32,
}

#[derive(Debug, Default, Eq, PartialEq)]
struct HiddenRuns {
    /// Rows hidden by the user or by a collapsed row group.
    manual: Vec<RowRun>,
    filtered: Vec<RowRun>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SkippedRows {
    /// Rows that a filter hides (SUBTOTAL 1 to 11).
    Filtered,
    /// Every hidden row (SUBTOTAL 101 to 111, AGGREGATE options 1, 3, 5 and 7).
    Hidden,
}

#[derive(Debug, Default)]
pub(crate) struct RowVisibility(Option<Box<HiddenRuns>>);

/// The hidden rows of one walk, as merged runs, with the position of the
/// first run that may still hold a later row. Asking about rows in ascending
/// order costs one step per run, not a search per row.
#[derive(Debug, Default)]
pub(crate) struct HiddenRowCursor {
    runs: Vec<RowRun>,
    next: usize,
}

impl HiddenRowCursor {
    /// Whether `row` is hidden. Rows must come in ascending order.
    #[inline]
    pub(crate) fn skips(&mut self, row: u32) -> bool {
        while self.runs.get(self.next).is_some_and(|run| run.end < row) {
            self.next += 1;
        }
        self.runs.get(self.next).is_some_and(|run| run.start <= row)
    }
}

impl RowVisibility {
    /// Replaces both kinds of hidden row. Each slice holds `[start, end]`
    /// pairs of inclusive rows in ascending order without overlap. Returns
    /// `None`, and keeps the old rows, when a slice breaks that rule;
    /// otherwise whether the hidden rows changed.
    pub(crate) fn replace(&mut self, manual: &[u32], filtered: &[u32]) -> Option<bool> {
        Some(self.store(HiddenRuns {
            manual: parse_runs(manual)?,
            filtered: parse_runs(filtered)?,
        }))
    }

    /// Replaces the rows that a filter hides by all of `0..row_count` but the
    /// ascending `kept` ones; `None` when no filter is on. Returns `None`, and
    /// keeps the old rows, when `kept` is out of order or past the sheet.
    pub(crate) fn replace_filtered(
        &mut self,
        kept: Option<&[u32]>,
        row_count: u32,
    ) -> Option<bool> {
        let filtered = match kept {
            Some(rows) => missing_runs(rows, row_count)?,
            None => Vec::new(),
        };
        let manual = self
            .0
            .as_ref()
            .map_or_else(Vec::new, |own| own.manual.clone());
        Some(self.store(HiddenRuns { manual, filtered }))
    }

    /// Replaces the other hidden rows, which come in order as their first and last
    /// row. Returns whether the hidden rows changed.
    pub(crate) fn replace_manual(&mut self, runs: impl Iterator<Item = (u32, u32)>) -> bool {
        let mut manual = Vec::new();
        for (start, end) in runs {
            push_merged(&mut manual, RowRun { start, end });
        }

        let filtered = self
            .0
            .as_ref()
            .map_or_else(Vec::new, |own| own.filtered.clone());
        self.store(HiddenRuns { manual, filtered })
    }

    /// Keeps `next`; whether the hidden rows changed.
    fn store(&mut self, next: HiddenRuns) -> bool {
        let stored = (!next.manual.is_empty() || !next.filtered.is_empty()).then(|| Box::new(next));
        if self.0 == stored {
            return false;
        }

        self.0 = stored;
        true
    }

    /// As [`Self::hidden_rows`], for rows hidden by hand and by a filter.
    pub(crate) fn all_hidden_rows(&self) -> HiddenRowCursor {
        self.hidden_rows(SkippedRows::Hidden)
    }

    /// A cursor over the rows that `skipped` leaves out, for a walk down the
    /// rows in ascending order.
    pub(crate) fn hidden_rows(&self, skipped: SkippedRows) -> HiddenRowCursor {
        let Some(runs) = &self.0 else {
            return HiddenRowCursor::default();
        };
        if skipped == SkippedRows::Filtered || runs.manual.is_empty() {
            return HiddenRowCursor {
                runs: runs.filtered.clone(),
                next: 0,
            };
        }

        let mut merged = Vec::with_capacity(runs.filtered.len() + runs.manual.len());
        let (mut filtered, mut manual) = (
            runs.filtered.iter().peekable(),
            runs.manual.iter().peekable(),
        );
        loop {
            let next = match (filtered.peek(), manual.peek()) {
                (Some(left), Some(right)) if left.start <= right.start => filtered.next(),
                (Some(_) | None, Some(_)) => manual.next(),
                (Some(_), None) => filtered.next(),
                (None, None) => break,
            };
            if let Some(&run) = next {
                push_merged(&mut merged, run);
            }
        }
        HiddenRowCursor {
            runs: merged,
            next: 0,
        }
    }

    /// Shifts the runs at or below `at` down by `count`. A run that `at`
    /// splits stays hidden on both sides; the new rows are visible.
    pub(crate) fn insert_rows(&mut self, at: u32, count: u32) {
        self.rebuild(|runs| runs_after_insert(runs, at, count));
    }

    /// Drops rows `at..at + count` and moves later runs up.
    pub(crate) fn delete_rows(&mut self, at: u32, count: u32) {
        self.rebuild(|runs| runs_after_delete(runs, at, count));
    }

    fn rebuild(&mut self, mut shift: impl FnMut(Vec<RowRun>) -> Vec<RowRun>) {
        let Some(runs) = &mut self.0 else {
            return;
        };

        runs.manual = shift(std::mem::take(&mut runs.manual));
        runs.filtered = shift(std::mem::take(&mut runs.filtered));
        if runs.manual.is_empty() && runs.filtered.is_empty() {
            self.0 = None;
        }
    }

    pub(crate) fn add_memory_stats(&self, stats: &mut StoreMemoryStats) {
        let Some(runs) = &self.0 else {
            return;
        };

        let metadata = stats.owner_mut(SHEET_INDEXES_METADATA);
        let size = size_of::<HiddenRuns>();
        metadata.add_payload(size, size);
        metadata.add_vec::<RowRun>(runs.manual.len(), runs.manual.capacity());
        metadata.add_vec::<RowRun>(runs.filtered.len(), runs.filtered.capacity());
    }

    pub(crate) fn write_transfer(&self, out: &mut Writer) {
        let run_lists = self
            .0
            .as_deref()
            .map_or([&[][..], &[][..]], |runs| [&*runs.manual, &*runs.filtered]);
        for runs in run_lists {
            out.usize(runs.len());
            for run in runs {
                out.u32(run.start);
                out.u32(run.end);
            }
        }
    }

    pub(crate) fn read_transfer(input: &mut Reader<'_>) -> TransferResult<Self> {
        let mut read_packed_runs = || -> TransferResult<Vec<u32>> {
            let words = input.count()?.saturating_mul(WORDS_PER_RUN);
            let mut packed = Vec::with_capacity(words);
            for _ in 0..words {
                packed.push(input.u32()?);
            }
            Ok(packed)
        };
        let manual = read_packed_runs()?;
        let filtered = read_packed_runs()?;

        let mut visibility = Self::default();
        visibility
            .replace(&manual, &filtered)
            .ok_or("invalid hidden rows")?;
        Ok(visibility)
    }
}

/// A packed run is its first and its last row.
const WORDS_PER_RUN: usize = 2;

fn parse_runs(packed: &[u32]) -> Option<Vec<RowRun>> {
    let (pairs, odd_word) = packed.as_chunks::<WORDS_PER_RUN>();
    if !odd_word.is_empty() {
        return None;
    }

    let mut runs = Vec::new();
    for &[start, end] in pairs {
        let run = RowRun { start, end };
        let is_after_last = runs.last().is_none_or(|last: &RowRun| run.start > last.end);
        if run.start > run.end || !is_after_last {
            return None;
        }
        push_merged(&mut runs, run);
    }
    Some(runs)
}

/// The runs of `0..row_count` that the ascending `kept` rows leave out; `None`
/// when a kept row repeats, comes out of order or is past the sheet. The runs
/// are apart by at least one kept row, so none of them touch.
fn missing_runs(kept: &[u32], row_count: u32) -> Option<Vec<RowRun>> {
    let mut runs = Vec::new();
    let mut next = 0;
    for &row in kept {
        if row < next || row >= row_count {
            return None;
        }
        if row > next {
            runs.push(RowRun {
                start: next,
                end: row - 1,
            });
        }
        next = row + 1;
    }
    if next < row_count {
        runs.push(RowRun {
            start: next,
            end: row_count - 1,
        });
    }
    Some(runs)
}

/// `runs` after `count` rows are inserted at `at`, for
/// [`RowVisibility::insert_rows`].
fn runs_after_insert(runs: Vec<RowRun>, at: u32, count: u32) -> Vec<RowRun> {
    let mut out = Vec::with_capacity(runs.len() + 1);
    for run in runs {
        if run.end < at {
            push_merged(&mut out, run);
            continue;
        }

        if run.start < at {
            push_merged(&mut out, RowRun { end: at - 1, ..run });
        }
        push_merged(
            &mut out,
            RowRun {
                start: run.start.max(at).saturating_add(count),
                end: run.end.saturating_add(count),
            },
        );
    }
    out
}

/// `runs` after rows `at..at + count` are deleted, for
/// [`RowVisibility::delete_rows`].
fn runs_after_delete(runs: Vec<RowRun>, at: u32, count: u32) -> Vec<RowRun> {
    let end = at.saturating_add(count);
    let mut out = Vec::with_capacity(runs.len());
    for run in runs {
        if run.start < at {
            push_merged(
                &mut out,
                RowRun {
                    end: run.end.min(at - 1),
                    ..run
                },
            );
        }
        if run.end >= end {
            push_merged(
                &mut out,
                RowRun {
                    start: run.start.max(end) - count,
                    end: run.end - count,
                },
            );
        }
    }
    out
}

/// Appends `run`, which starts after every run in `runs`, and joins it to the
/// last run when the two touch, so equal row sets have equal runs.
fn push_merged(runs: &mut Vec<RowRun>, run: RowRun) {
    match runs.last_mut() {
        Some(last) if last.end.saturating_add(1) >= run.start => last.end = last.end.max(run.end),
        _ => runs.push(run),
    }
}

#[cfg(test)]
mod tests {
    use super::{RowVisibility, SkippedRows};
    use crate::memory::{StoreMemoryStats, SHEET_INDEXES_METADATA};

    fn hidden_rows(visibility: &RowVisibility, skipped: SkippedRows) -> Vec<u32> {
        let mut hidden = visibility.hidden_rows(skipped);
        (0..20).filter(|&row| hidden.skips(row)).collect()
    }

    #[test]
    fn rejects_unsorted_overlapping_or_odd_runs_and_keeps_the_old_rows() {
        let mut visibility = RowVisibility::default();
        visibility.replace(&[1, 1], &[]);

        for invalid in [&[4, 3][..], &[5, 6, 2, 3], &[1, 4, 4, 6], &[1]] {
            assert_eq!(visibility.replace(invalid, &[]), None);
            assert_eq!(visibility.replace(&[], invalid), None);
        }
        assert_eq!(hidden_rows(&visibility, SkippedRows::Hidden), [1]);
    }

    #[test]
    fn no_hidden_rows_hold_no_heap_and_clearing_frees_the_runs() {
        let mut visibility = RowVisibility::default();
        let mut stats = StoreMemoryStats::default();
        visibility.add_memory_stats(&mut stats);
        assert_eq!(stats.allocated_bytes(), 0);

        visibility.replace(&[0, 999_999], &[]);
        let mut stats = StoreMemoryStats::default();
        visibility.add_memory_stats(&mut stats);
        assert_eq!(stats.owner_mut(SHEET_INDEXES_METADATA).entries, 1);

        assert_eq!(visibility.replace(&[], &[]), Some(true));
        assert!(visibility.0.is_none());
    }

    #[test]
    fn inserted_rows_shift_runs_and_split_a_run_they_enter() {
        let mut visibility = RowVisibility::default();
        visibility.replace(&[2, 4, 8, 8], &[]);

        visibility.insert_rows(3, 2);

        assert_eq!(hidden_rows(&visibility, SkippedRows::Hidden), [2, 5, 6, 10]);
    }

    #[test]
    fn deleted_rows_drop_their_runs_and_join_the_rest() {
        let mut visibility = RowVisibility::default();
        visibility.replace(&[1, 3, 6, 7, 9, 12], &[]);

        visibility.delete_rows(3, 4);

        assert_eq!(
            hidden_rows(&visibility, SkippedRows::Hidden),
            [1, 2, 3, 5, 6, 7, 8]
        );
        visibility.delete_rows(0, 20);
        assert!(visibility.0.is_none());
    }
}
