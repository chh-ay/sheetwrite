//! Which rows or columns two versions of a sheet share.

use std::cmp::Ordering;

use sheetwrite_base::{Axis, LineShift, Lines};

/// Neighbouring rows or columns of the later version that were neighbours in the
/// earlier one too, or that are all new.
///
/// For whoever makes one version into the other, this is a hint: a wrong one costs work,
/// because the cells are compared afterwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeptLines {
    pub first: u32,
    pub count: u32,
    /// Where the first one was. `None` for new lines.
    pub earlier_first: Option<u32>,
}

impl KeptLines {
    /// The edits after which a sheet with `later_count` lines has `earlier_count` of them,
    /// and the kept ones stand where they were. Of lines in another order, those stay that
    /// follow each other in both versions and are the most together. `None` for more lines
    /// than a sheet can have.
    #[must_use]
    pub fn way_back(
        kept: &[Self],
        axis: Axis,
        later_count: u32,
        earlier_count: u32,
    ) -> Option<Vec<LineShift>> {
        let mut removed = Vec::new();
        let mut added = Vec::new();
        let (mut later, mut earlier) = (0, 0);
        let end = Run {
            first: later_count,
            earlier_first: earlier_count,
            count: 0,
        };

        for run in in_both_orders(kept, later_count, earlier_count)
            .into_iter()
            .chain([end])
        {
            let (new, gone) = (run.first - later, run.earlier_first - earlier);

            // Where both versions have other lines, these stay, and their cells are written.
            let replaced = new.min(gone);
            match new.cmp(&gone) {
                Ordering::Greater => {
                    let lines = Lines::new(axis, later + replaced, new - gone)?;
                    removed.push(LineShift::Remove(lines));
                }
                Ordering::Less => {
                    let lines = Lines::new(axis, earlier + replaced, gone - new)?;
                    added.push(LineShift::Insert(lines));
                }
                Ordering::Equal => {}
            }
            (later, earlier) = (run.first + run.count, run.earlier_first + run.count);
        }

        // From the last one, so that each finds its lines where they are now.
        removed.reverse();
        removed.extend(added);
        Some(removed)
    }
}

/// Lines that both versions have.
#[derive(Clone, Copy, Debug)]
struct Run {
    first: u32,
    earlier_first: u32,
    count: u32,
}

/// The best way to end at some line of the earlier version.
#[derive(Clone, Copy, Debug)]
struct BestEnd {
    earlier_end: u32,
    line_count: u32,
    last: usize,
}

/// Those of the runs that follow each other in both versions, with the most lines together.
/// What doesn't fit the sheets, or overlaps an earlier run, isn't among them.
fn in_both_orders(kept: &[KeptLines], later_count: u32, earlier_count: u32) -> Vec<Run> {
    let is_inside = |first: u32, count: u32, line_count: u32| {
        let after = first.checked_add(count);
        after.is_some_and(|end| end <= line_count)
    };
    let mut runs: Vec<Run> = Vec::with_capacity(kept.len());
    runs.extend(kept.iter().filter_map(|run| {
        let (first, earlier_first, count) = (run.first, run.earlier_first?, run.count);
        let fits =
            is_inside(first, count, later_count) && is_inside(earlier_first, count, earlier_count);
        (fits && count > 0).then_some(Run {
            first,
            earlier_first,
            count,
        })
    }));
    runs.sort_unstable_by_key(|run| run.first);
    let mut next = 0;
    runs.retain(|run| {
        let is_free = run.first >= next;
        if is_free {
            next = run.first + run.count;
        }
        is_free
    });

    // A later end is in it only with more lines, so both numbers go up.
    let mut best: Vec<BestEnd> = Vec::new();
    let best_until = |best: &[BestEnd], line: u32| {
        let count = best.partition_point(|end| end.earlier_end <= line);
        count.checked_sub(1).and_then(|at| best.get(at).copied())
    };
    let mut before: Vec<Option<usize>> = Vec::with_capacity(runs.len());
    for (place, run) in runs.iter().enumerate() {
        let followed = best_until(&best, run.earlier_first);
        before.push(followed.map(|end| end.last));
        let new = BestEnd {
            earlier_end: run.earlier_first + run.count,
            line_count: followed.map_or(0, |end| end.line_count) + run.count,
            last: place,
        };

        let is_beaten =
            best_until(&best, new.earlier_end).is_some_and(|end| end.line_count >= new.line_count);
        if !is_beaten {
            // Those that end no earlier and have no more lines go.
            let from = best.partition_point(|end| end.earlier_end < new.earlier_end);
            let to = best.partition_point(|end| end.line_count <= new.line_count);
            best.splice(from..to, [new]);
        }
    }

    let mut chosen = Vec::new();
    let mut at = best.last().map(|end| end.last);
    while let Some(place) = at {
        chosen.extend(runs.get(place).copied());
        at = before.get(place).copied().flatten();
    }
    chosen.reverse();
    chosen
}

#[cfg(test)]
mod tests;
