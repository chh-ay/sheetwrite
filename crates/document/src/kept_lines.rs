//! Which rows or columns two versions of a sheet share.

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
    /// and the kept ones stand where they were. Of lines in another order, only those stay
    /// that follow each other in both versions. `None` for more lines than a sheet can have.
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
        let end = (later_count, earlier_count, 0);
        let runs = kept.iter();
        let runs = runs.filter_map(|run| Some((run.first, run.earlier_first?, run.count)));

        for (first, earlier_first, count) in runs.chain([end]) {
            let is_inside = |first: u32, line_count| {
                first
                    .checked_add(count)
                    .is_some_and(|after| after <= line_count)
            };
            if !is_inside(first, later_count) || !is_inside(earlier_first, earlier_count) {
                continue;
            }
            let (Some(new), Some(gone)) =
                (first.checked_sub(later), earlier_first.checked_sub(earlier))
            else {
                continue;
            };

            // Where both versions have other lines, these stay, and their cells are written.
            let replaced = new.min(gone);
            if new > gone {
                let lines = Lines::new(axis, later + replaced, new - gone)?;
                removed.push(LineShift::Remove(lines));
            } else if gone > new {
                let lines = Lines::new(axis, earlier + replaced, gone - new)?;
                added.push(LineShift::Insert(lines));
            }
            (later, earlier) = (first + count, earlier_first + count);
        }

        // From the last one, so that each finds its lines where they are now.
        removed.reverse();
        removed.extend(added);
        Some(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn run(first: u32, count: u32, earlier_first: Option<u32>) -> KeptLines {
        KeptLines {
            first,
            count,
            earlier_first,
        }
    }

    /// Each line by its number in the later version, `None` for an empty new one.
    fn after(edits: &[LineShift], later_count: u32) -> Vec<Option<u32>> {
        let mut lines: Vec<_> = (0..later_count).map(Some).collect();
        for edit in edits {
            match edit {
                LineShift::Insert(new) => {
                    let first = new.first() as usize;
                    let empty = (0..new.count()).map(|_| None);
                    lines.splice(first..first, empty);
                }
                LineShift::Remove(gone) => {
                    lines.drain(gone.first() as usize..=gone.last() as usize);
                }
                LineShift::Move(_) => panic!("lines are not moved back"),
            }
        }
        lines
    }

    fn rows_back(kept: &[KeptLines], later_count: u32, earlier_count: u32) -> Vec<LineShift> {
        KeptLines::way_back(kept, Axis::Row, later_count, earlier_count).unwrap()
    }

    #[test]
    fn kept_lines_stand_where_they_were() {
        // Row 1 is new, and two rows went from between the others.
        let kept = [run(0, 1, None), run(1, 2, Some(0)), run(3, 2, Some(4))];

        let lines = after(&rows_back(&kept, 5, 6), 5);

        assert_eq!(lines, [Some(1), Some(2), None, None, Some(3), Some(4)]);
    }

    #[test]
    fn lines_that_others_replaced_stay_in_their_place() {
        let kept = [run(0, 1, Some(0)), run(1, 2, None), run(3, 1, Some(3))];

        assert_eq!(rows_back(&kept, 4, 4), []);
    }

    /// Runs that lie outside, overlap or go backwards, too.
    #[test]
    fn any_hint_gives_the_sheet_its_earlier_size() {
        let numbers = [0, 1, 3, u32::MAX];
        let mut runs = Vec::new();
        for first in numbers {
            for count in numbers {
                runs.push(run(first, count, None));
                runs.extend(numbers.map(|earlier| run(first, count, Some(earlier))));
            }
        }

        for &one in &runs {
            for &next in &runs {
                for (later_count, earlier_count) in [(4, 4), (4, 1), (1, 4), (0, 3), (3, 0)] {
                    let edits = rows_back(&[one, next], later_count, earlier_count);

                    let lines = after(&edits, later_count);
                    assert_eq!(lines.len(), earlier_count as usize, "{one:?}, {next:?}");
                }
            }
        }
    }
}
