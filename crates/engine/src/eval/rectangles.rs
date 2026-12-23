//! Finds the rectangles of cells that meet a range, without a look at each.

use crate::sheet_handle::SheetHandle;
use crate::sorting::{key96, sort_by_key96};
use crate::types::CellRange;

/// Rectangles with a value each, by sheet and first row, and a tree over their
/// last rows that skips those which end above a range.
pub(super) struct Rectangles<T> {
    entries: Vec<(CellRange, T)>,
    /// Node `i` holds the largest last row below it. Its children are `2i` and
    /// `2i + 1`, and leaf `leaves + k` is entry `k`.
    last_rows: Vec<u32>,
    leaves: usize,
    /// The first and last sheet, and the rows and columns that hold them all.
    bounds: Option<(SheetHandle, CellRange)>,
}

impl<T: Copy> Rectangles<T> {
    pub(super) fn new(mut entries: Vec<(CellRange, T)>) -> Self {
        sort_by_key96(&mut entries, |(range, _)| {
            key96(range.sheet.raw(), range.row_start, range.col_start)
        });
        let leaves = entries.len().next_power_of_two();
        let mut last_rows = vec![0; leaves * 2];
        for (leaf, (range, _)) in last_rows[leaves..].iter_mut().zip(&entries) {
            *leaf = range.row_end;
        }
        for node in (1..leaves).rev() {
            last_rows[node] = last_rows[2 * node].max(last_rows[2 * node + 1]);
        }

        let bounds = entries.split_first().map(|(&(first, _), rest)| {
            let around = rest.iter().fold(first, |around, (range, _)| CellRange {
                sheet: range.sheet,
                row_start: around.row_start.min(range.row_start),
                col_start: around.col_start.min(range.col_start),
                row_end: around.row_end.max(range.row_end),
                col_end: around.col_end.max(range.col_end),
            });
            (first.sheet, around)
        });

        Self {
            entries,
            last_rows,
            leaves,
            bounds,
        }
    }

    /// Whether a rectangle may share a cell with `cells`. Most formulas read
    /// cells far from every spill, and this needs no search.
    #[inline]
    fn may_meet(&self, cells: CellRange) -> bool {
        self.bounds.is_some_and(|(first_sheet, around)| {
            first_sheet <= cells.sheet
                && cells.sheet <= around.sheet
                && around.row_start <= cells.row_end
                && cells.row_start <= around.row_end
                && around.col_start <= cells.col_end
                && cells.col_start <= around.col_end
        })
    }

    /// The first rectangle at place `from` or later that shares a cell with
    /// `cells`: its place and its value.
    pub(super) fn next_meeting(&self, cells: CellRange, from: usize) -> Option<(usize, T)> {
        if !self.may_meet(cells) {
            return None;
        }
        let first = self
            .entries
            .partition_point(|(range, _)| range.sheet < cells.sheet);
        let end = self.entries.partition_point(|(range, _)| {
            (range.sheet, range.row_start) <= (cells.sheet, cells.row_end)
        });

        let mut place = from.max(first);
        loop {
            place = self.next_ending_below(place, end, cells.row_start)?;
            let (range, value) = self.entries[place];
            if range.col_start <= cells.col_end && cells.col_start <= range.col_end {
                return Some((place, value));
            }
            place += 1;
        }
    }

    pub(super) fn all_meeting(&self, cells: CellRange) -> impl Iterator<Item = T> + '_ {
        let mut from = 0;
        std::iter::from_fn(move || {
            let (place, value) = self.next_meeting(cells, from)?;
            from = place + 1;
            Some(value)
        })
    }

    /// The first place in `from..end` whose rectangle ends in row `row` or below.
    fn next_ending_below(&self, from: usize, end: usize, row: u32) -> Option<usize> {
        if from >= end {
            return None;
        }

        let mut node = self.leaves + from;
        while self.last_rows[node] < row {
            // To the next subtree on the right, from as high up as possible.
            while node % 2 == 1 {
                node /= 2;
            }
            if node == 0 {
                return None;
            }
            node += 1;
        }
        while node < self.leaves {
            node *= 2;
            if self.last_rows[node] < row {
                node += 1;
            }
        }
        Some(node - self.leaves).filter(|&place| place < end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support::xorshift;

    #[test]
    fn rectangles_that_meet_a_range_are_all_found_in_order() {
        let mut seed = 0x9E37_79B9;
        for count in 0..70 {
            let mut random_range = || {
                let mut draw = |bound| xorshift(&mut seed, bound) as u32;
                let (row, column) = (draw(30), draw(8));
                CellRange {
                    sheet: SheetHandle::from_raw(draw(2)),
                    row_start: row,
                    col_start: column,
                    row_end: row + draw(6),
                    col_end: column + draw(3),
                }
            };
            let entries: Vec<_> = (0..count).map(|value| (random_range(), value)).collect();
            let rectangles = Rectangles::new(entries.clone());
            for _ in 0..20 {
                let cells = random_range();
                let mut found: Vec<_> = rectangles.all_meeting(cells).collect();
                found.sort_unstable();
                let meets = |range: CellRange| {
                    range.sheet == cells.sheet
                        && range.row_start <= cells.row_end
                        && cells.row_start <= range.row_end
                        && range.col_start <= cells.col_end
                        && cells.col_start <= range.col_end
                };
                let expected: Vec<_> = entries
                    .iter()
                    .filter(|(range, _)| meets(*range))
                    .map(|&(_, value)| value)
                    .collect();
                assert_eq!(found, expected, "{cells:?} among {entries:?}");
            }
        }
    }
}
